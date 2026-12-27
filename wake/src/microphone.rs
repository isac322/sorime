//! The microphone, through `pw-record`.
use sorime::wake::RATE;
use sorime_wake::CHUNK;
use std::{io, process::Stdio};
use tokio::{
    io::AsyncReadExt,
    process::{Child, ChildStdout, Command},
};

pub struct Microphone {
    /// Killed when this is dropped.
    _recorder: Child,
    output: ChildStdout,
    /// What does not fill a piece yet.
    data: Vec<u8>,
}

impl Microphone {
    pub fn start(source: Option<&str>) -> io::Result<Self> {
        let mut recorder = Command::new("pw-record");
        recorder.args(["--raw", &format!("--rate={RATE}"), "--channels=1", "--format=s16", "--latency=80ms"]);
        if let Some(source) = source {
            // Waits for the chosen microphone, and does not take another one.
            recorder.args(["--target", source, "--properties", "{ node.dont-fallback = true, node.linger = true }"]);
        }
        let mut recorder = recorder.arg("-").stdin(Stdio::null()).stdout(Stdio::piped()).kill_on_drop(true).spawn()?;
        let output = recorder.stdout.take().expect("stdout is piped");
        Ok(Self { _recorder: recorder, output, data: Vec::with_capacity(4 * CHUNK) })
    }

    /// The next piece of sound. None if the recording ended. Nothing is lost if this is cancelled.
    pub async fn next(&mut self) -> Option<Box<[i16; CHUNK]>> {
        while self.data.len() < 2 * CHUNK {
            if self.output.read_buf(&mut self.data).await.unwrap_or(0) == 0 {
                return None;
            }
        }
        let piece = std::array::from_fn(|i| i16::from_le_bytes([self.data[2 * i], self.data[2 * i + 1]]));
        self.data.drain(..2 * CHUNK);
        Some(Box::new(piece))
    }
}
