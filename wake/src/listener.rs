//! Finds the wake word in sound that goes on, and the place where the word ends.
use crate::{CHUNK, Detector, TAIL, Verifier, WINDOW};
use sorime::wake::{Entry, RATE};
use std::collections::VecDeque;

/// Pieces of sound that stay in memory.
const KEPT: usize = WINDOW / CHUNK;
/// Pieces after a detection in which there is no other one.
const REST: usize = 2 * RATE as usize / CHUNK;
/// The score starts to rise from zero when the last sound of the word was heard. How long it
/// takes to reach the threshold depends on the speaker and on what he says next.
const RISING: f32 = 0.02;
/// It can rise for this many pieces, about a second.
const LONGEST_RISE: usize = 12;

/// The model thinks that it heard the word.
pub struct Heard {
    /// The second look agrees, if there is one.
    pub accepted: bool,
    /// The sound from the end of the word until now.
    pub rest: Vec<i16>,
}

struct Hit {
    /// Pieces since the end of the word.
    age: usize,
    /// Pieces to hear before the second look.
    wait: usize,
}

pub struct Listener {
    detector: Detector,
    threshold: f32,
    /// With the lowest margin that it accepts.
    second_look: Option<(Verifier, f32)>,
    /// The last pieces and their scores.
    sound: VecDeque<([i16; CHUNK], f32)>,
    hit: Option<Hit>,
    resting: usize,
}

impl Listener {
    /// None if the word is not trained, or in a way that is unknown here.
    pub fn open(word: &Entry) -> Result<Option<Self>, String> {
        let (Some(trained), Some(model)) = (&word.trained, word.model()) else { return Ok(None) };
        let second_look = match trained.margin {
            Some(margin) => match Verifier::open(&word.word)? {
                Some(verifier) => Some((verifier, margin)),
                None => return Ok(None),
            },
            None => None,
        };
        let detector = Detector::open(&model)?;
        let sound = VecDeque::with_capacity(KEPT + 1);
        Ok(Some(Self { detector, threshold: trained.threshold, second_look, sound, hit: None, resting: 0 }))
    }

    /// Forgets everything it heard.
    pub fn reset(&mut self) {
        self.detector.reset();
        self.sound.clear();
        self.hit = None;
        self.resting = 0;
    }

    pub fn feed(&mut self, sound: &[i16; CHUNK]) -> Result<Option<Heard>, String> {
        let score = self.detector.feed(&sound.map(|s| f32::from(s) / 32768.0))?;
        self.sound.push_back((*sound, score));
        if self.sound.len() > KEPT {
            self.sound.pop_front();
        }
        self.resting = self.resting.saturating_sub(1);
        if let Some(hit) = &mut self.hit {
            hit.age += 1;
            hit.wait -= 1;
        } else if score >= self.threshold && self.resting == 0 {
            self.resting = REST;
            let rise = self.sound.iter().rev().take(LONGEST_RISE).take_while(|(_, s)| *s >= RISING).count();
            // The word ends with the first of these pieces.
            let wait = if self.second_look.is_some() { TAIL / CHUNK } else { 0 };
            self.hit = Some(Hit { age: rise.saturating_sub(1), wait });
        }
        let Some(hit) = self.hit.take_if(|h| h.wait == 0) else { return Ok(None) };
        let accepted = match &mut self.second_look {
            Some((verifier, least)) => {
                let audio: Vec<f32> = self.sound.iter().flat_map(|(s, _)| s).map(|s| f32::from(*s) / 32768.0).collect();
                verifier.margin(&audio, audio.len() - TAIL)? >= *least
            }
            None => true,
        };
        let rest = self.sound.iter().skip(self.sound.len().saturating_sub(hit.age)).flat_map(|(s, _)| *s).collect();
        Ok(Some(Heard { accepted, rest }))
    }
}
