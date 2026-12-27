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
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// The second look agrees, if there is one.
    pub accepted: bool,
    pub score: f32,
    pub margin: Option<f32>,
    /// The sound from the end of the word until now.
    pub rest: Vec<i16>,
}

struct Hit {
    score: f32,
    /// Pieces since the end of the word.
    age: usize,
    /// Pieces to hear before the second look.
    wait: usize,
}

pub struct Listener {
    detector: Detector,
    threshold: f32,
    second_look: Option<(Verifier, f32)>,
    /// The last pieces and their scores.
    sound: VecDeque<([i16; CHUNK], f32)>,
    hit: Option<Hit>,
    resting: usize,
}

impl Listener {
    /// `threshold` is for the score of the detector, and the number of the verifier for its margin.
    pub fn new(detector: Detector, threshold: f32, second_look: Option<(Verifier, f32)>) -> Self {
        Self { detector, threshold, second_look, sound: VecDeque::with_capacity(KEPT + 1), hit: None, resting: 0 }
    }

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
        Ok(Some(Self::new(Detector::open(&model)?, trained.threshold, second_look)))
    }

    /// Forgets everything it heard.
    pub fn reset(&mut self) {
        self.detector.reset();
        self.sound.clear();
        self.hit = None;
        self.resting = 0;
    }

    /// The score of the last piece.
    pub fn score(&self) -> f32 {
        self.sound.back().map_or(0.0, |(_, score)| *score)
    }

    pub fn feed(&mut self, sound: &[i16; CHUNK]) -> Result<Option<Heard>, String> {
        let score = self.detector.feed(&sound.map(|s| f32::from(s) / 32768.0))?;
        self.sound.push_back((*sound, score));
        if self.sound.len() > KEPT {
            self.sound.pop_front();
        }
        self.resting = self.resting.saturating_sub(1);
        if let Some(hit) = &mut self.hit {
            hit.score = hit.score.max(score);
            hit.age += 1;
            hit.wait -= 1;
        } else if score >= self.threshold && self.resting == 0 {
            self.resting = REST;
            let rise = self.sound.iter().rev().take(LONGEST_RISE).take_while(|(_, s)| *s >= RISING).count();
            // The word ends with the first of these pieces.
            let wait = if self.second_look.is_some() { TAIL / CHUNK } else { 0 };
            self.hit = Some(Hit { score, age: rise.saturating_sub(1), wait });
        }
        let Some(hit) = self.hit.take_if(|h| h.wait == 0) else { return Ok(None) };
        let margin = match &mut self.second_look {
            Some((verifier, _)) => {
                let audio: Vec<f32> = self.sound.iter().flat_map(|(s, _)| s).map(|s| f32::from(*s) / 32768.0).collect();
                Some(verifier.margin(&audio, audio.len().saturating_sub(TAIL))?)
            }
            None => None,
        };
        let accepted = self.second_look.as_ref().zip(margin).is_none_or(|((_, least), margin)| margin >= *least);
        let rest = self.sound.iter().skip(self.sound.len().saturating_sub(hit.age)).flat_map(|(s, _)| *s).collect();
        Ok(Some(Heard { accepted, score: hit.score, margin, rest }))
    }
}
