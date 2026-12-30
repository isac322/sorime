//! Finds the wake word in sound that goes on, and the place where the word ends.
use crate::{CHUNK, Detector, REST};
use sorime::wake::Entry;
use std::collections::VecDeque;

/// The score starts to rise from zero when the last sound of the word was heard. How long it
/// takes to reach the threshold depends on the speaker and on what he says next.
const RISING: f32 = 0.02;
/// It can rise for this many pieces, about a second.
const LONGEST_RISE: usize = 12;

pub struct Listener {
    detector: Detector,
    threshold: f32,
    /// The last pieces and their scores, as many as the score can rise.
    sound: VecDeque<([i16; CHUNK], f32)>,
    resting: usize,
}

impl Listener {
    /// None if the word is not trained.
    pub fn open(word: &Entry) -> Result<Option<Self>, String> {
        let (Some(trained), Some(model)) = (&word.trained, word.model()) else { return Ok(None) };
        let detector = Detector::open(&model)?;
        let sound = VecDeque::with_capacity(LONGEST_RISE + 1);
        Ok(Some(Self { detector, threshold: trained.threshold, sound, resting: 0 }))
    }

    /// Forgets everything it heard.
    pub fn reset(&mut self) {
        self.detector.reset();
        self.sound.clear();
        self.resting = 0;
    }

    /// Returns the sound from the end of the word until now, if this is the piece that tells it.
    pub fn feed(&mut self, sound: &[i16; CHUNK]) -> Result<Option<Vec<i16>>, String> {
        let score = self.detector.feed(&sound.map(|s| f32::from(s) / 32768.0))?;
        self.sound.push_back((*sound, score));
        if self.sound.len() > LONGEST_RISE {
            self.sound.pop_front();
        }
        self.resting = self.resting.saturating_sub(1);
        if score < self.threshold || self.resting > 0 {
            return Ok(None);
        }
        self.resting = REST;
        let rise = self.sound.iter().rev().take_while(|(_, s)| *s >= RISING).count();
        // The word ends with the first of these pieces.
        let after = self.sound.len() - rise.saturating_sub(1);
        Ok(Some(self.sound.iter().skip(after).flat_map(|(s, _)| *s).collect()))
    }
}
