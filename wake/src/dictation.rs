//! A dictation that a wake word started: `sorime --stdin`, and the sound for it.
use sorime::{
    config,
    vad::{Change, Pauses},
    wake::RATE,
};
use std::{
    fs, io,
    path::Path,
    process::Stdio,
};
use tokio::{
    io::AsyncWriteExt,
    process::{Child, Command},
    sync::mpsc,
    task::JoinHandle,
};

pub struct Dictation {
    program: Child,
    /// None after the last sound.
    sound: Option<mpsc::UnboundedSender<Vec<u8>>>,
    writer: JoinHandle<()>,
    pauses: Pauses,
    /// Samples before the first speech, and how many there may be.
    silent: usize,
    limit: usize,
}

impl Dictation {
    /// `sound` is what was said after the wake word until now.
    pub fn start(program: &Path, silence_ms: usize, sound: &[i16]) -> io::Result<Self> {
        let mut program = Command::new(program).arg("--stdin").stdin(Stdio::piped()).spawn()?;
        let mut input = program.stdin.take().expect("stdin is piped");
        let (sender, mut pieces) = mpsc::unbounded_channel::<Vec<u8>>();
        // The microphone does not wait until the dictation has started.
        let writer = tokio::spawn(async move {
            while let Some(piece) = pieces.recv().await {
                if input.write_all(&piece).await.is_err() {
                    break;
                }
            }
        });
        let limit = silence_ms * RATE as usize / 1000;
        let mut dictation = Self { program, sound: Some(sender), writer, pauses: Pauses::new(silence_ms), silent: 0, limit };
        dictation.hear(sound);
        Ok(dictation)
    }

    pub fn hear(&mut self, sound: &[i16]) {
        let Some(sender) = &self.sound else { return };
        // Fails if the dictation was stopped by the shortcut.
        let _ = sender.send(sound.iter().flat_map(|s| s.to_le_bytes()).collect());
        let change = self.pauses.feed(sound.iter().copied(), |_| {});
        self.silent = if self.pauses.speaking() { 0 } else { self.silent + sound.len() };
        if change == Change::Ended || self.silent >= self.limit.max(1) {
            self.finish();
        }
    }

    /// There is no more sound. The program goes on until the last text is there.
    pub fn finish(&mut self) {
        self.sound = None;
    }

    pub async fn ended(&mut self) {
        let _ = self.program.wait().await;
    }

    /// Waits until the program has all the sound.
    pub async fn hand_over(mut self) {
        self.finish();
        let _ = self.writer.await;
    }
}

/// The pid of the dictation that runs, whatever started it. It must not take the lock to find out:
/// a dictation that starts in this moment would take it for another one.
fn running() -> Option<i32> {
    let pid = fs::read_to_string(config::runtime_file("sorime.pid")).ok()?.trim().parse().ok().filter(|pid| *pid > 0)?;
    // The file of a killed one still has its number.
    fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|name| name.trim_end() == "sorime").then_some(pid)
}

pub fn is_running() -> bool {
    running().is_some()
}

/// Ends the dictation that runs as the shortcut does. Its last text still arrives.
pub fn stop_running() {
    if let Some(pid) = running() {
        // SAFETY: only sends a signal.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}
