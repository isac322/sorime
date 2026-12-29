//! A dictation that a wake word started: `sorime --stdin`, and the sound for it.
use sorime::config;
use std::{fs, io, path::Path, process::Stdio};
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
}

impl Dictation {
    /// `sound` is what was said after the wake word until now. The program ends by itself after the silence,
    /// because it knows better than the sound alone whether somebody still speaks.
    pub fn start(program: &Path, silence_ms: usize, sound: &[i16]) -> io::Result<Self> {
        let mut program = Command::new(program).args(["--stdin", "--silence", &silence_ms.to_string()]).stdin(Stdio::piped()).spawn()?;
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
        let dictation = Self { program, sound: Some(sender), writer };
        dictation.hear(sound);
        Ok(dictation)
    }

    pub fn hear(&self, sound: &[i16]) {
        let Some(sender) = &self.sound else { return };
        // Fails after the dictation has stopped.
        let _ = sender.send(sound.iter().flat_map(|s| s.to_le_bytes()).collect());
    }

    /// Whether only the last text is missing.
    pub fn is_finishing(&self) -> bool {
        self.sound.is_none()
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

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Recording,
    /// Its microphone is off, and the last text is on its way.
    Finishing,
}

/// The dictation that runs, whatever started it, and its pid. It must not take the lock to find out:
/// a dictation that starts in this moment would take it for another one.
fn running() -> Option<(i32, Phase)> {
    let file = fs::read_to_string(config::runtime_file("sorime.pid")).ok()?;
    let mut lines = file.lines();
    let pid = lines.next()?.trim().parse().ok().filter(|pid| *pid > 0)?;
    let phase = if lines.next().is_some() { Phase::Finishing } else { Phase::Recording };
    // The file of a killed one still has its number.
    fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|name| name.trim_end() == "sorime").then_some((pid, phase))
}

pub fn phase() -> Option<Phase> {
    running().map(|(_, phase)| phase)
}

/// Ends the dictation that runs as the shortcut does. Its last text still arrives.
pub fn stop_running() {
    if let Some((pid, _)) = running() {
        // SAFETY: only sends a signal.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}
