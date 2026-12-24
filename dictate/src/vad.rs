//! Finds pauses in speech, for models that do not do it themselves.

use earshot::Detector;

/// Samples of one frame.
const FRAME_SIZE: usize = 256;
/// Milliseconds of one frame at 16 kHz.
pub const FRAME_MS: usize = 16;
const SPEECH: f32 = 0.6;
const SILENCE: f32 = 0.4;
/// Consecutive frames of speech that start an utterance. A click is shorter.
const MIN_SPEECH: usize = 5;

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    None,
    Started,
    Ended,
}

pub struct Pauses {
    detector: Box<Detector>,
    /// Samples that do not fill a frame yet.
    rest: Vec<i16>,
    silence_frames: usize,
    speaking: bool,
    /// Consecutive frames of speech while silent, of silence while speaking.
    run: usize,
}

impl Pauses {
    pub fn new(silence_ms: usize) -> Self {
        Self {
            detector: Detector::default_boxed(),
            rest: Vec::with_capacity(FRAME_SIZE),
            silence_frames: silence_ms.div_ceil(FRAME_MS).max(1),
            speaking: false,
            run: 0,
        }
    }

    pub fn speaking(&self) -> bool {
        self.speaking
    }

    /// Silence at the end of an utterance so far.
    pub fn silent_ms(&self) -> usize {
        if self.speaking { self.run * FRAME_MS } else { 0 }
    }

    /// Takes 16 kHz audio. Reports the last change within it and the probability of speech in each
    /// complete frame.
    pub fn feed(&mut self, samples: impl IntoIterator<Item = i16>, mut frame: impl FnMut(f32)) -> Change {
        let mut change = Change::None;
        for sample in samples {
            self.rest.push(sample);
            if self.rest.len() < FRAME_SIZE {
                continue;
            }
            let score = self.detector.predict_i16(&self.rest);
            self.rest.clear();
            frame(score);
            let continues = if self.speaking { score < SILENCE } else { score > SPEECH };
            self.run = if continues { self.run + 1 } else { 0 };
            if self.run >= if self.speaking { self.silence_frames } else { MIN_SPEECH } {
                self.speaking = !self.speaking;
                self.run = 0;
                change = if self.speaking { Change::Started } else { Change::Ended };
            }
        }
        change
    }
}

/// 16-bit little-endian samples.
pub fn samples(data: &[u8]) -> impl Iterator<Item = i16> {
    data.as_chunks().0.iter().map(|s| i16::from_le_bytes(*s))
}
