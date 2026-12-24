//! Dictation: microphone -> speech recognition -> sorime-proxy.
//!
//! Run once to start and again to stop.

use sorime::{
    config::{self, Config, Session},
    connection::{self, Connection, Error},
    i18n::{self, tr, trf},
    protocol::Event,
};
use std::{
    collections::VecDeque,
    env, fs,
    io::{Read, Write},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    process::ChildStdout,
    signal::unix::{Signal, SignalKind, signal},
    sync::mpsc,
    time::{Instant, sleep, sleep_until, timeout},
};
use tokio_tungstenite::tungstenite::Message;

/// Pieces of audio per second.
const CHUNKS: usize = 10;
const MAX_FAILURES: u32 = 5;
/// Of 32767. A live microphone is noisier than this.
const SILENCE_PEAK: u16 = 100;
/// How long to wait for the last text after the recording was stopped.
const STOP_LIMIT: Duration = Duration::from_secs(10);
/// A processor may need this long for the last sentence.
const LOCAL_STOP_LIMIT: Duration = Duration::from_secs(60);
const PING_EVERY: Duration = Duration::from_secs(10);
/// Without any frame, not even a pong, the connection is dead.
const DEAD_AFTER: Duration = Duration::from_secs(25);

fn runtime_file(name: &str) -> PathBuf {
    PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join(name)
}

fn notify(text: &str, urgency: &str) {
    let _ = Command::new("notify-send")
        .args(["-a", "Sorime", "-i", "audio-input-microphone", "-t", "4000", "-u", urgency])
        .args(["-h", "string:x-canonical-private-synchronous:sorime", &tr("Dictation"), text])
        .status();
}

struct Dictation {
    config: Config,
    session: Session,
    api_key: String,
    /// Closed at the end of the recording.
    audio: mpsc::UnboundedReceiver<Vec<u8>>,
    proxy: mpsc::UnboundedSender<String>,
    /// Sent since the last final text, sent again after a reconnect.
    unconfirmed: VecDeque<Vec<u8>>,
    interim: bool,
    stopping: bool,
    failures: u32,
}

impl Dictation {
    fn forget_audio(&mut self, keep: usize) {
        let excess = self.unconfirmed.len().saturating_sub(keep);
        self.unconfirmed.drain(..excess);
    }

    fn send_text(&self, kind: char, text: &str) {
        let text = self.config.replace(&text.split_whitespace().collect::<Vec<_>>().join(" "));
        let _ = self.proxy.send(format!("{kind}{text}\n"));
    }

    /// Returns when the connection should be replaced or the dictation is complete.
    async fn listen(&mut self) -> Result<(), Error> {
        let mut connection = Connection::open(&self.session, &self.api_key).await?;
        let started = Instant::now();
        for data in &self.unconfirmed {
            connection.audio(data).await?;
        }
        if self.stopping {
            connection.finish().await?;
        }
        let (reports_end, remote) = (connection.reports_end(), connection.is_remote());
        let mut leaving = false;
        let mut done = false;
        let mut patience = if reports_end { stop_limit(&self.session) } else { Duration::from_secs(3) };
        // Of text or the end of the recording.
        let mut last_progress = Instant::now();
        let mut last_frame = Instant::now();
        let mut next_ping = Instant::now() + PING_EVERY;
        while !done {
            tokio::select! {
                data = self.audio.recv(), if !self.stopping => match data {
                    Some(data) => {
                        self.unconfirmed.push_back(data);
                        connection.audio(&self.unconfirmed[self.unconfirmed.len() - 1]).await?;
                    }
                    None => {
                        self.stopping = true;
                        last_progress = Instant::now();
                        connection.finish().await?;
                    }
                },
                events = connection.next() => {
                    last_frame = Instant::now();
                    for event in events? {
                        last_progress = last_frame;
                        match event {
                            Event::Interim(text) => {
                                self.interim = true;
                                self.failures = 0;
                                if self.config.interim {
                                    self.send_text('P', &text);
                                }
                            }
                            Event::Final(text) => {
                                self.interim = false;
                                self.failures = 0;
                                self.send_text('C', &text);
                                // Speech may have resumed while the final text was on its way.
                                self.forget_audio(CHUNKS / 2);
                                if self.stopping && !reports_end {
                                    patience = Duration::from_secs(1);
                                }
                            }
                            Event::Send(message) => connection.answer(message).await?,
                            Event::Leaving => leaving = true,
                            Event::Done => done = true,
                            Event::Refused(m) => return Err(Error::Refused(m)),
                            Event::Lost(m) => return Err(Error::Lost(m)),
                            Event::Ready => {}
                        }
                    }
                }
                () = sleep_until(last_progress + patience), if self.stopping => break,
                () = sleep_until(next_ping), if remote => {
                    if last_frame.elapsed() > DEAD_AFTER {
                        return Err(Error::Lost("no answer".into()));
                    }
                    next_ping = Instant::now() + PING_EVERY;
                    connection.answer(Message::Ping(Default::default())).await?;
                }
            }
            if !self.interim {
                // The first interim text follows the speech within 3 seconds.
                self.forget_audio(3 * CHUNKS);
            }
            leaving |= started.elapsed() > connection.lifetime();
            if leaving && !self.interim && !self.stopping {
                break;
            }
        }
        connection.close().await;
        Ok(())
    }

    async fn run(mut self) -> Result<(), String> {
        loop {
            match self.listen().await {
                Ok(()) if self.stopping => return Ok(()),
                Ok(()) => {}
                Err(e) => {
                    self.failures += 1;
                    eprintln!("connection failed: {}", e.message());
                    if matches!(e, Error::Refused(_)) || self.failures >= MAX_FAILURES {
                        return Err(connection::failure(&self.session, e.message()));
                    }
                    sleep(Duration::from_millis(300) * self.failures).await;
                }
            }
        }
    }
}

fn stop_limit(session: &Session) -> Duration {
    if session.provider.is_local() { LOCAL_STOP_LIMIT } else { STOP_LIMIT }
}

/// Waits a moment, because KWin restarts the proxy after a crash.
async fn connect_proxy() -> Result<UnixStream, String> {
    let path = runtime_file("sorime.sock");
    for _ in 0..30 {
        if let Ok(stream) = UnixStream::connect(&path).await {
            return Ok(stream);
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err(tr("Dictation is not connected to KWin. Open Sorime Settings to connect it."))
}

/// Writes lines until the sender is gone and reconnects when the proxy restarts. Returns the text
/// that found no text field.
async fn feed_proxy(mut stream: UnixStream, mut lines: mpsc::UnboundedReceiver<String>) -> Result<String, String> {
    let mut buffer = [0; 256];
    loop {
        let alive = tokio::select! {
            line = lines.recv() => match line {
                Some(line) => stream.write_all(line.as_bytes()).await.is_ok(),
                None => {
                    let mut undelivered = Vec::new();
                    let _ = stream.shutdown().await;
                    let _ = stream.read_to_end(&mut undelivered).await;
                    return Ok(String::from_utf8_lossy(&undelivered).into_owned());
                }
            },
            read = stream.read(&mut buffer) => matches!(read, Ok(1..)),
        };
        if !alive {
            sleep(Duration::from_millis(200)).await;
            stream = connect_proxy().await?;
        }
    }
}

async fn record(mut recording: ChildStdout, rate: u32, audio: mpsc::UnboundedSender<Vec<u8>>) {
    let (mut peak, mut chunks) = (0, 0);
    // 16-bit samples.
    let size = rate as usize / CHUNKS * 2;
    let mut data = vec![0; size];
    while recording.read_exact(&mut data).await.is_ok() {
        if chunks < 30 {
            chunks += 1;
            let loudest = data.as_chunks().0.iter().map(|s| i16::from_le_bytes(*s).unsigned_abs()).max();
            peak = peak.max(loudest.unwrap_or(0));
            if chunks == 30 && peak < SILENCE_PEAK {
                notify(&tr("The microphone is silent. Check the input device."), "normal");
            }
        }
        if audio.send(std::mem::replace(&mut data, vec![0; size])).is_err() {
            break;
        }
    }
}

async fn stop_requested(term: &mut Signal, int: &mut Signal) {
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
    }
}

async fn dictate(term: &mut Signal, int: &mut Signal) -> Result<(), String> {
    let config = Config::load(&config::path())?;
    let session = config.session()?;
    let api_key = config.api_key()?;
    let rate = connection::rate(&session);
    let limit = stop_limit(&session);
    let notifications = config.notifications;
    let proxy = connect_proxy().await?;

    let mut recorder = tokio::process::Command::new("pw-record");
    recorder.args(["--raw", &format!("--rate={rate}"), "--channels=1", "--format=s16"]);
    if let Some(source) = &config.source {
        recorder.args(["--target", source]);
    }
    let mut recorder = recorder
        .arg("-")
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| trf("Could not run pw-record: {}", e))?;
    let recording = recorder.stdout.take().expect("stdout is piped");

    if config.keep_awake {
        // tail ends with this process, however it ends.
        let _ = Command::new("kde-inhibit")
            .args(["--power", "--screenSaver", "tail", &format!("--pid={}", std::process::id()), "-f", "/dev/null"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    let (audio_tx, audio) = mpsc::unbounded_channel();
    let (proxy_tx, lines) = mpsc::unbounded_channel();
    tokio::spawn(record(recording, rate, audio_tx));
    let mut feeder = tokio::spawn(feed_proxy(proxy, lines));
    let dictation = Dictation {
        config,
        session,
        api_key,
        audio,
        proxy: proxy_tx,
        unconfirmed: VecDeque::new(),
        interim: false,
        stopping: false,
        failures: 0,
    };
    // Owns the sender for `feeder`: the text is complete when it ends or is dropped.
    let mut running = Box::pin(dictation.run());
    if notifications {
        notify(&tr("Listening"), "low");
    }

    // Outside of the macro, where xgettext finds it.
    let interrupted = || tr("The recording stopped. Check the microphone.");
    let result = tokio::select! {
        result = &mut running => result.and(Err(interrupted())),
        // It ends by itself only when the proxy is gone.
        result = &mut feeder => return result.map_err(|e| e.to_string())?.map(drop),
        () = stop_requested(term, int) => {
            if let Some(pid) = recorder.id() {
                // SAFETY: the child was not waited for, so the pid is still its own.
                unsafe { libc::kill(pid as i32, libc::SIGTERM) };
            }
            timeout(limit, &mut running).await.unwrap_or(Ok(()))
        }
    };
    drop(running);
    let undelivered = feeder.await.map_err(|e| e.to_string())??;
    if !undelivered.is_empty() {
        copy(&undelivered);
        notify(&tr("There was no text field. The remaining text is in the clipboard."), "normal");
    } else if notifications && result.is_ok() {
        notify(&tr("Finished"), "low");
    }
    result
}

fn copy(text: &str) {
    if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

async fn run() -> Result<(), String> {
    let error = |e: std::io::Error| e.to_string();
    let path = runtime_file("sorime.pid");
    let mut lock = fs::OpenOptions::new().read(true).append(true).create(true).open(path).map_err(error)?;
    if lock.try_lock().is_err() {
        let mut pid = String::new();
        lock.read_to_string(&mut pid).map_err(error)?;
        // Empty while the other process is just starting.
        if let Ok(pid) = pid.trim().parse::<i32>()
            && pid > 0
        {
            // SAFETY: the lock proves that the process still runs.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        return Ok(());
    }
    // Before the pid is known to others: the default action would end this process.
    let mut term = signal(SignalKind::terminate()).map_err(error)?;
    let mut int = signal(SignalKind::interrupt()).map_err(error)?;
    lock.set_len(0).map_err(error)?;
    lock.write_all(std::process::id().to_string().as_bytes()).map_err(error)?;
    let result = dictate(&mut term, &mut int).await;
    let _ = lock.set_len(0);
    result
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    i18n::init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            notify(&e, "critical");
            ExitCode::FAILURE
        }
    }
}
