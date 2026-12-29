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

/// The detector takes quiet speech for silence, and such speech would be lost. So quiet audio is made
/// louder for it. Noise is not raised to the level of speech: the gain has a limit.
struct Level(f32);

impl Level {
    /// Loudness of speech that the detector knows well.
    const SPEECH: f32 = 3000.0;
    const MAX_GAIN: f32 = 10.0;
    /// Per frame of silence. A quiet speaker is heard within seconds after a loud one.
    const DECAY: f32 = 0.99;
    /// Per frame of speech. Slow, or the noise in a pause would become as loud as the words before
    /// it, and the pause would not be found.
    const DECAY_SPEAKING: f32 = 0.998;

    fn adjust(&mut self, frame: &mut [i16], speaking: bool) {
        let power = frame.iter().map(|s| f32::from(*s).powi(2)).sum::<f32>() / frame.len() as f32;
        self.0 = power.sqrt().max(self.0 * if speaking { Self::DECAY_SPEAKING } else { Self::DECAY });
        let gain = (Self::SPEECH / self.0.max(1.0)).clamp(1.0, Self::MAX_GAIN);
        for sample in frame {
            // Limited to the range of the type.
            *sample = (f32::from(*sample) * gain) as i16;
        }
    }
}

#[derive(PartialEq)]
pub enum Change {
    None,
    Started,
    Ended,
}

pub struct Pauses {
    detector: Box<Detector>,
    level: Level,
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
            level: Level(0.0),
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
            self.level.adjust(&mut self.rest, self.speaking);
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

/// How long nobody has spoken. `Pauses` starts again at each short noise, so that no quiet word is cut
/// off. In a room that is not quiet, a pause of some seconds would never end for it. Here only what is
/// long enough to start an utterance counts as speech.
pub struct Silence {
    detector: Box<Detector>,
    level: Level,
    rest: Vec<i16>,
    /// The score of speech.
    speech: f32,
    run: usize,
    frames: usize,
    heard: bool,
}

impl Default for Silence {
    fn default() -> Self {
        Self::above(SPEECH)
    }
}

impl Silence {
    fn above(speech: f32) -> Self {
        Self { detector: Detector::default_boxed(), level: Level(0.0), rest: Vec::with_capacity(FRAME_SIZE), speech, run: 0, frames: 0, heard: false }
    }

    /// Also takes quiet sounds for speech.
    pub fn careful() -> Self {
        Self::above(SILENCE)
    }

    /// Takes 16 kHz audio. Returns the milliseconds since the last speech, or since the start.
    pub fn feed(&mut self, samples: impl IntoIterator<Item = i16>) -> usize {
        for sample in samples {
            self.rest.push(sample);
            if self.rest.len() < FRAME_SIZE {
                continue;
            }
            self.level.adjust(&mut self.rest, true);
            self.run = if self.detector.predict_i16(&self.rest) > self.speech { self.run + 1 } else { 0 };
            self.frames = if self.run >= MIN_SPEECH { 0 } else { self.frames + 1 };
            self.heard |= self.frames == 0;
            self.rest.clear();
        }
        self.frames * FRAME_MS
    }

    /// Whether the last speech is not longer ago than this, and not forgotten.
    pub fn heard_within(&self, ms: usize) -> bool {
        self.heard && self.frames * FRAME_MS < ms
    }

    /// Forgets the speech that is longer ago than this.
    pub fn forget_before(&mut self, ms: usize) {
        self.heard = self.heard_within(ms);
    }
}

/// 16-bit little-endian samples.
pub fn samples(data: &[u8]) -> impl Iterator<Item = i16> {
    data.as_chunks().0.iter().map(|s| i16::from_le_bytes(*s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inv11_quiet_speech_is_raised_and_silence_is_not() {
        let mut level = Level(0.0);
        let mut hear = |amplitude: i16, seconds: usize, speaking: bool| {
            let mut frame = [0; FRAME_SIZE];
            for _ in 0..seconds * 1000 / FRAME_MS {
                frame = std::array::from_fn(|i| if i % 2 == 0 { amplitude } else { -amplitude });
                level.adjust(&mut frame, speaking);
            }
            frame[0]
        };
        assert_eq!(hear(8000, 1, true), 8000, "loud speech stays as it is");
        assert!(hear(300, 1, true) < 700, "noise in a pause");
        assert_eq!(hear(300, 9, false), 3000, "a quiet speaker after a loud one");
        assert_eq!(hear(10, 9, false), 100, "noise stays far below speech");
        assert_eq!(hear(i16::MAX, 1, true), i16::MAX);
    }
}
