//! Dictation: microphone -> speech recognition -> sorime-proxy.
//!
//! Run once to start and again to stop. With `--stdin` the sound comes from standard input, as
//! 16-bit samples at 16 kHz, and the dictation stops at its end. With `--silence` and milliseconds
//! after it, a pause of that length ends it too.

use sorime::{
    config::{self, Config, Session},
    connection::{self, Connection, Error},
    delivery::{self, Delivery, Text},
    i18n::{self, tr, trf},
    protocol::Event,
    text, vad,
};
use std::{
    collections::VecDeque,
    env,
    f64::consts::PI,
    fs,
    io::{Read, Write},
    net::Shutdown,
    os::{fd::FromRawFd, unix::net::UnixStream as StdStream},
    pin::pin,
    process::{Command, ExitCode, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    net::UnixStream,
    process::ChildStdout,
    signal::unix::{Signal, SignalKind, signal},
    sync::mpsc,
    time::{Instant, sleep, sleep_until, timeout},
};
use tokio_tungstenite::tungstenite::Message;

/// Pieces of audio per second.
const CHUNKS: usize = 10;
/// Of the sound on standard input.
const INPUT_RATE: u32 = 16000;
const MAX_FAILURES: u32 = 5;
/// Of 32767. A live microphone is noisier than this.
const SILENCE_PEAK: u16 = 100;
/// How long to wait for the last text after the recording was stopped.
const STOP_LIMIT: Duration = Duration::from_secs(10);
/// A processor may need this long for the last sentence.
const LOCAL_STOP_LIMIT: Duration = Duration::from_secs(60);
const PING_EVERY: Duration = Duration::from_secs(10);
/// The first text follows the speech within this time.
const FIRST_TEXT: Duration = Duration::from_secs(3);
/// Without any frame, not even a pong, the connection is dead.
const DEAD_AFTER: Duration = Duration::from_secs(25);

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
    proxy: mpsc::UnboundedSender<Text>,
    /// Sent since the last final text, sent again after a reconnect.
    unconfirmed: VecDeque<Vec<u8>>,
    /// Finds speech in what was sent since the last final text.
    speech: vad::Silence,
    /// Text that is not final yet. Empty between utterances.
    interim: String,
    stopping: bool,
    failures: u32,
    /// Ends the dictation by itself.
    pause: Option<Pause>,
}

/// Ends a dictation that the wake word started.
struct Pause {
    limit: Duration,
    /// Milliseconds since the last speech in the sound, for a model that shows no text while somebody speaks,
    /// or shows it late. Otherwise the last text or the end of its sentence counts, whatever is heard.
    silent: Option<Arc<AtomicUsize>>,
}

impl Pause {
    fn new(limit: Duration, session: &Session) -> Self {
        let (provider, model) = (session.provider, &session.model);
        // Nobody knows how a model of the user behaves, until it shows text while he speaks.
        let shows_text = provider.knows(model) && provider.is_live(model) && !provider.is_local();
        Self { limit, silent: (!shows_text).then(Arc::default) }
    }

    fn is_over(&self, textless: Duration) -> bool {
        self.silent.as_ref().map_or(textless, |s| Duration::from_millis(s.load(Relaxed) as u64)) >= self.limit
    }
}

impl Dictation {
    fn forget_audio(&mut self, keep: usize) {
        let excess = self.unconfirmed.len().saturating_sub(keep);
        self.unconfirmed.drain(..excess);
    }

    fn send(&self, text: fn(String) -> Text, words: &str) {
        let _ = self.proxy.send(text(self.config.replace(&text::line(words))));
    }

    /// Whether text appears while somebody speaks.
    fn is_live(&self) -> bool {
        let provider = self.session.provider;
        provider.is_live(&self.session.model) && (self.config.interim || !provider.is_local())
    }

    /// Seconds of audio that may contain speech without any text so far.
    fn unheard(&self) -> usize {
        if self.is_live() { FIRST_TEXT.as_secs() as usize } else { 30 }
    }

    /// Whether text may still come for what was sent.
    fn is_text_due(&self) -> bool {
        !self.interim.is_empty() || connection::rate(&self.session) != INPUT_RATE || self.speech.is_heard()
    }

    /// Returns when the connection should be replaced or the dictation is over, and then whether
    /// everything that was said has become final text.
    async fn listen(&mut self) -> Result<bool, Error> {
        let mut connection = Connection::open(&self.session, &self.api_key).await?;
        let started = Instant::now();
        for data in &self.unconfirmed {
            connection.audio(data).await?;
        }
        let (reports_end, remote) = (connection.reports_end(), connection.is_remote());
        if self.stopping {
            finish(&mut connection).await?;
        }
        // The service noticed speech, and its text is still to come.
        let mut speech = false;
        // Something arrived after the end of the recording, at least the answer to the ping.
        let mut answered = false;
        let mut leaving = false;
        let mut done = false;
        let mut patience = if reports_end { stop_limit(&self.session) } else { Duration::from_secs(3) };
        // Of text or the end of the recording.
        let mut last_progress = Instant::now();
        let mut last_frame = Instant::now();
        // Of new text or the end of a sentence. A short pause must not end the dictation before its first text.
        let mut last_text = Instant::now() + self.pause.as_ref().map_or(Duration::ZERO, |p| FIRST_TEXT.saturating_sub(p.limit));
        let mut next_ping = Instant::now() + PING_EVERY;
        while !done {
            tokio::select! {
                data = self.audio.recv(), if !self.stopping => match data {
                    Some(data) => {
                        self.speech.feed(vad::samples(&data));
                        self.unconfirmed.push_back(data);
                        connection.audio(&self.unconfirmed[self.unconfirmed.len() - 1]).await?;
                    }
                    None => {
                        self.stopping = true;
                        mark_stopping();
                        last_progress = Instant::now();
                        if reports_end || started.elapsed() < FIRST_TEXT || speech || self.is_text_due() {
                            finish(&mut connection).await?;
                        } else {
                            done = true;
                        }
                    }
                },
                events = connection.next() => {
                    last_frame = Instant::now();
                    answered |= self.stopping;
                    for event in events? {
                        last_progress = last_frame;
                        match event {
                            Event::Interim(text) => {
                                self.failures = 0;
                                if text != self.interim {
                                    last_text = last_frame;
                                }
                                if remote && let Some(pause) = &mut self.pause {
                                    pause.silent = None;
                                }
                                if self.config.interim {
                                    self.send(Text::Interim, &text);
                                }
                                self.interim = text;
                            }
                            // For a noise at the very end Gemini reports no end. Speech there gets its text.
                            Event::Speech(true) if self.stopping => {}
                            Event::Speech(started) => speech = started,
                            Event::Final(text) => {
                                self.interim.clear();
                                speech = false;
                                self.failures = 0;
                                last_text = last_frame;
                                self.send(Text::Final, &text);
                                // Speech may have resumed while the final text was on its way.
                                self.forget_audio(CHUNKS / 2);
                                self.speech.forget_before(500);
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
                () = sleep_until(last_progress + if speech { STOP_LIMIT } else { patience }), if self.stopping => {
                    // Without a sign of the service, `speech` is not known. Noise counts as speech for
                    // the detector, so it decides only if the connection seems to be dead.
                    done = !reports_end && !speech && (answered || !self.is_text_due());
                    break;
                }
                () = sleep_until(next_ping), if remote => {
                    if last_frame.elapsed() > DEAD_AFTER {
                        return Err(Error::Lost(tr("The service did not answer in time.")));
                    }
                    next_ping = Instant::now() + PING_EVERY;
                    connection.answer(Message::Ping(Default::default())).await?;
                }
            }
            if self.interim.is_empty() {
                self.forget_audio(self.unheard() * CHUNKS);
            }
            if self.pause.as_ref().is_some_and(|p| p.is_over(last_text.elapsed())) {
                // What was recorded until now is still sent.
                self.audio.close();
            }
            leaving |= started.elapsed() > connection.lifetime();
            if leaving && self.interim.is_empty() && !self.stopping {
                break;
            }
        }
        connection.close().await;
        // Silence at the end is normal only for services that do not report it.
        Ok(done && self.interim.is_empty())
    }

    async fn run(&mut self) -> Result<(), String> {
        loop {
            match self.listen().await {
                Ok(complete) if self.stopping => return if complete { Ok(()) } else { Err(incomplete()) },
                Ok(_) => {}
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

/// There is no more audio. The ping shows whether a service without text is still there.
async fn finish(connection: &mut Connection) -> Result<(), Error> {
    connection.finish().await?;
    if !connection.reports_end() {
        connection.answer(Message::Ping(Default::default())).await?;
    }
    Ok(())
}

/// Tells `sorime-wake` that the microphone is off already. The last text may take a moment.
fn mark_stopping() {
    let file = fs::OpenOptions::new().append(true).open(config::runtime_file("sorime.pid"));
    let _ = file.and_then(|mut f| f.write_all(b"\nstopping"));
}

fn stop_limit(session: &Session) -> Duration {
    if session.provider.is_local() { LOCAL_STOP_LIMIT } else { STOP_LIMIT }
}

fn incomplete() -> String {
    tr("The last words may be missing, because no result arrived for them.")
}

/// Converts 16-bit samples to another rate, piece by piece.
struct Resampler {
    /// The two rates without their common factor.
    from: usize,
    to: usize,
    /// Weights of the samples around each of the `to` places between two samples.
    weights: Vec<[f32; 2 * Self::HALF]>,
    samples: Vec<f32>,
    /// Place of the next result in `samples`, counted in parts of 1 / `to`.
    next: usize,
}

impl Resampler {
    /// Samples on each side that count for a result.
    const HALF: usize = 16;

    fn new(from: u32, to: u32) -> Self {
        let mut divisor = (from, to);
        while divisor.1 > 0 {
            divisor = (divisor.1, divisor.0 % divisor.1);
        }
        let (from, to) = ((from / divisor.0) as usize, (to / divisor.0) as usize);
        // Nothing above what the lower rate can carry.
        let cutoff = (to as f64 / from as f64).min(1.0);
        let weights = (0..to).map(|place| {
            let weight = |i: usize| {
                let distance = i as f64 - (Self::HALF - 1) as f64 - place as f64 / to as f64;
                let angle = PI * distance * cutoff;
                let sinc = if angle == 0.0 { 1.0 } else { angle.sin() / angle };
                (cutoff * sinc * (PI * distance / (2 * Self::HALF) as f64).cos().powi(2)) as f32
            };
            std::array::from_fn(weight)
        });
        Self { from, to, weights: weights.collect(), samples: vec![0.0; Self::HALF - 1], next: (Self::HALF - 1) * to }
    }

    /// The little-endian samples that are complete with these ones, or all at the end.
    fn feed(&mut self, samples: impl Iterator<Item = i16>, is_end: bool) -> Vec<u8> {
        self.samples.extend(samples.map(f32::from));
        if is_end {
            self.samples.resize(self.samples.len() + Self::HALF, 0.0);
        }
        let mut result = Vec::new();
        while self.next / self.to + Self::HALF < self.samples.len() {
            let around = &self.samples[self.next / self.to + 1 - Self::HALF..];
            let sum: f32 = self.weights[self.next % self.to].iter().zip(around).map(|(w, s)| w * s).sum();
            // Limited to the range of the type.
            result.extend_from_slice(&(sum.round() as i16).to_le_bytes());
            self.next += self.from;
        }
        let done = (self.next / self.to + 1 - Self::HALF).min(self.samples.len());
        self.samples.drain(..done);
        self.next -= done * self.to;
        result
    }
}

/// Sound from standard input. It ends early when the returned socket is shut down. `silent` gets the
/// milliseconds since the last speech.
fn standard_input(rate: u32, silent: Option<Arc<AtomicUsize>>) -> std::io::Result<(UnixStream, StdStream)> {
    let (sound, mut writer) = StdStream::pair()?;
    let stop = writer.try_clone()?;
    sound.set_nonblocking(true)?;
    // Reading from any kind of file can block, so it has a thread. The process does not wait for it.
    thread::spawn(move || {
        // SAFETY: nothing else in this program uses standard input. It is closed at the end, so
        // that the other side notices.
        let mut input = unsafe { fs::File::from_raw_fd(0) };
        let mut resampler = Resampler::new(INPUT_RATE, rate);
        let (mut data, mut filled) = ([0; 4096], 0);
        let mut silence = vad::Silence::default();
        loop {
            let n = input.read(&mut data[filled..]).unwrap_or(0);
            filled += n;
            if let Some(silent) = &silent {
                silent.store(silence.feed(vad::samples(&data[..filled])), Relaxed);
            }
            let sound = resampler.feed(vad::samples(&data[..filled]), n == 0);
            if writer.write_all(&sound).is_err() || n == 0 {
                break;
            }
            // Half a sample stays for the next time.
            data[0] = data[filled - 1];
            filled %= 2;
        }
        let _ = writer.shutdown(Shutdown::Both);
    });
    Ok((UnixStream::from_std(sound)?, stop))
}

async fn record(mut recording: impl AsyncRead + Unpin, rate: u32, audio: mpsc::UnboundedSender<Vec<u8>>) {
    let (mut peak, mut chunks) = (0, 0);
    // 16-bit samples.
    let size = rate as usize / CHUNKS * 2;
    let mut data = Vec::with_capacity(size);
    // The last piece may be shorter.
    while (&mut recording).take(size as u64).read_to_end(&mut data).await.is_ok_and(|n| n > 0) {
        if chunks < 30 {
            chunks += 1;
            let loudest = vad::samples(&data).map(i16::unsigned_abs).max();
            peak = peak.max(loudest.unwrap_or(0));
            if chunks == 30 && peak < SILENCE_PEAK {
                notify(&tr("The microphone is silent. Check the input device."), "normal");
            }
        }
        if audio.send(std::mem::replace(&mut data, Vec::with_capacity(size))).is_err() {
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

/// Where the sound comes from, and how to end it.
enum Source {
    Microphone(tokio::process::Child),
    Input(StdStream),
}

impl Source {
    fn stop(&self) {
        match self {
            Self::Microphone(recorder) => {
                if let Some(pid) = recorder.id() {
                    // SAFETY: the child was not waited for, so the pid is still its own.
                    unsafe { libc::kill(pid as i32, libc::SIGTERM) };
                }
            }
            Self::Input(input) => drop(input.shutdown(Shutdown::Both)),
        }
    }
}

fn microphone(config: &Config, rate: u32) -> Result<(ChildStdout, Source), String> {
    let mut recorder = tokio::process::Command::new("pw-record");
    recorder.args(["--raw", &format!("--rate={rate}"), "--channels=1", "--format=s16"]);
    if let Some(source) = &config.source {
        recorder.args(["--target", source]);
    }
    let mut recorder = recorder.arg("-").stdout(Stdio::piped()).kill_on_drop(true).spawn().map_err(|e| trf("Could not run pw-record: {}", e))?;
    let recording = recorder.stdout.take().expect("stdout is piped");
    Ok((recording, Source::Microphone(recorder)))
}

async fn dictate(input: Input, term: &mut Signal, int: &mut Signal) -> Result<(), String> {
    let config = Config::load(&config::path())?;
    let session = config.session()?;
    let api_key = config.api_key()?;
    let rate = connection::rate(&session);
    let limit = stop_limit(&session);
    let notifications = config.notifications;
    let path = config::runtime_file("sorime.sock");
    let proxy = delivery::connect(&path).await?;

    let (audio_tx, audio) = mpsc::unbounded_channel();
    let from_input = input != Input::Microphone;
    let pause = match input {
        Input::Until(limit) => Some(Pause::new(limit, &session)),
        _ => None,
    };
    let source = if from_input {
        let (sound, stop) = standard_input(rate, pause.as_ref().and_then(|p| p.silent.clone())).map_err(|e| e.to_string())?;
        tokio::spawn(record(sound, rate, audio_tx));
        Source::Input(stop)
    } else {
        let (recording, source) = microphone(&config, rate)?;
        tokio::spawn(record(recording, rate, audio_tx));
        source
    };

    if config.keep_awake {
        // tail ends with this process, however it ends.
        let _ = Command::new("kde-inhibit")
            .args(["--power", "--screenSaver", "tail", &format!("--pid={}", std::process::id()), "-f", "/dev/null"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    let (proxy_tx, texts) = mpsc::unbounded_channel();
    let mut feeder = tokio::spawn(Delivery::new(path, proxy).run(texts));
    let mut dictation = Dictation {
        config,
        session,
        api_key,
        audio,
        proxy: proxy_tx,
        unconfirmed: VecDeque::new(),
        speech: vad::Silence::careful(),
        interim: String::new(),
        stopping: false,
        failures: 0,
        pause,
    };
    if notifications {
        notify(&tr("Listening"), "low");
    }

    // Outside of the macro, where xgettext finds it.
    let interrupted = || tr("The recording stopped. Check the microphone.");
    let result = {
        let mut running = pin!(dictation.run());
        tokio::select! {
            result = &mut running => if from_input { result } else { result.and(Err(interrupted())) },
            // It ends by itself only when the proxy is gone.
            delivered = &mut feeder => {
                let (undelivered, result) = delivered.map_err(|e| e.to_string())?;
                return result.map_err(|e| hand_over(&undelivered, Some(e)).unwrap_or_default());
            }
            () = stop_requested(term, int) => {
                source.stop();
                mark_stopping();
                timeout(limit, &mut running).await.unwrap_or_else(|_| Err(incomplete()))
            }
        }
    };
    if !dictation.interim.is_empty() {
        // Better than nothing: no final text will come.
        dictation.send(Text::Final, &dictation.interim);
    }
    // The text is complete when its sender is gone.
    drop(dictation);
    let (undelivered, delivered) = feeder.await.map_err(|e| e.to_string())?;
    match hand_over(&undelivered, result.and(delivered).err()) {
        Some(problem) => Err(problem),
        None => {
            if notifications && undelivered.is_empty() {
                notify(&tr("Finished"), "low");
            }
            Ok(())
        }
    }
}

/// Gives text without a text field to the user. Returns what he has to know about failures.
fn hand_over(text: &str, problem: Option<String>) -> Option<String> {
    if text.is_empty() {
        return problem;
    }
    let copied = copy(text);
    let place = match copied {
        Ok(()) => tr("There was no text field. The remaining text is in the clipboard."),
        Err(_) => trf("There was no text field, and the clipboard cannot be used. The remaining text: {}", text),
    };
    if problem.is_none() && copied.is_ok() {
        notify(&place, "normal");
        return None;
    }
    Some(problem.into_iter().chain([place]).collect::<Vec<_>>().join("\n"))
}

fn copy(text: &str) -> std::io::Result<()> {
    let mut child = Command::new("wl-copy").stdin(Stdio::piped()).spawn()?;
    let written = child.stdin.take().expect("stdin is piped").write_all(text.as_bytes());
    let status = child.wait()?;
    written.and(if status.success() { Ok(()) } else { Err(std::io::Error::other(status.to_string())) })
}

/// Where the sound comes from.
#[derive(Clone, Copy, PartialEq)]
enum Input {
    Microphone,
    /// Until its end.
    Standard,
    /// Until its end, or until nobody has spoken for this time.
    Until(Duration),
}

impl Input {
    fn new(arguments: &[String]) -> Self {
        match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["--stdin", "--silence", ms] if let Ok(ms) = ms.parse() => Self::Until(Duration::from_millis(ms)),
            ["--stdin", ..] => Self::Standard,
            _ => Self::Microphone,
        }
    }
}

async fn run(input: Input) -> Result<(), String> {
    let error = |e: std::io::Error| e.to_string();
    let path = config::runtime_file("sorime.pid");
    let mut lock = fs::OpenOptions::new().read(true).append(true).create(true).open(path).map_err(error)?;
    if lock.try_lock().is_err() {
        // The wake word does not stop what the user started in the same moment.
        if input != Input::Microphone {
            return Ok(());
        }
        let mut pid = String::new();
        lock.read_to_string(&mut pid).map_err(error)?;
        // Empty while the other process is just starting.
        if let Some(Ok(pid)) = pid.lines().next().map(str::parse::<i32>)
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
    let result = dictate(input, &mut term, &mut int).await;
    let _ = lock.set_len(0);
    result
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    i18n::init();
    match run(Input::new(&env::args().skip(1).collect::<Vec<_>>())).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            notify(&e, "critical");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inv11_a_pause_ends_a_dictation() {
        let over = |silent: Option<usize>, textless: u64| {
            let pause = Pause { limit: Duration::from_secs(5), silent: silent.map(|ms| Arc::new(ms.into())) };
            pause.is_over(Duration::from_millis(textless))
        };
        assert!(over(None, 5000) && !over(None, 4900));
        assert!(over(Some(5000), 0) && !over(Some(4900), 60_000), "this service shows no text before a pause");

        let hears = |provider: &str, model: &str| {
            let config = format!("provider = \"{provider}\"\n[providers.{provider}]\nmodel = \"{model}\"");
            Pause::new(Duration::ZERO, &toml::from_str::<Config>(&config).unwrap().session().unwrap()).silent.is_some()
        };
        assert!(!hears("gemini", "") && !hears("openai", "gpt-live-transcribe"));
        assert!(hears("openai", "gpt-transcribe") && hears("openai", "my-own-model") && hears("local", ""));
    }

    #[test]
    fn inv11_resampling_keeps_every_moment() {
        // A tone that both rates can carry, in pieces of odd lengths.
        let tone = |rate: u32| move |i: usize| (10000.0 * (2.0 * PI * 440.0 * i as f64 / f64::from(rate)).sin()).round() as i16;
        let sound: Vec<i16> = (0..16000).map(tone(16000)).collect();
        for rate in [16000, 24000, 48000, 8000] {
            let mut resampler = Resampler::new(16000, rate);
            let mut result: Vec<u8> = sound.chunks(777).flat_map(|piece| resampler.feed(piece.iter().copied(), false)).collect();
            result.extend(resampler.feed(std::iter::empty(), true));
            let result: Vec<i16> = vad::samples(&result).collect();
            assert_eq!(result.len(), rate as usize, "one second at {rate} Hz");
            // The tone starts and ends suddenly.
            let edge = rate as usize / 500;
            let error = (edge..result.len() - edge).map(|i| (result[i] - tone(rate)(i)).abs()).max().unwrap();
            assert!(error <= if rate == 16000 { 0 } else { 40 }, "{error} at {rate} Hz");
        }
    }
}
