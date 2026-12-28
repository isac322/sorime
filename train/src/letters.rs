//! Finds where a text is said in a recording, letter by letter, in any language.
use crate::sound::SECOND;
use ort::{session::Session, value::TensorRef};
use sorime::{
    models::{self, LETTERS, LETTERS_TOKENS},
    text,
};
use std::{collections::HashMap, fs};
use unicode_normalization::UnicodeNormalization;

const BLANK: usize = 0;
/// The network names a letter this much before its sound ends, measured against another aligner.
const LAG: usize = SECOND * 6 / 100;

pub struct Letters {
    session: Session,
    ids: HashMap<char, usize>,
}

/// How likely each letter is in each frame, as logarithms.
pub struct Heard {
    frames: Vec<f32>,
    letters: usize,
    samples: usize,
}

impl Letters {
    pub fn open() -> Result<Self, String> {
        let path = |id| models::model(id).expect("a file of the training").path();
        let tokens = fs::read_to_string(path(LETTERS_TOKENS)).map_err(|e| e.to_string())?;
        let letter = |line: &str| {
            let (token, id) = line.rsplit_once(' ')?;
            let mut letters = token.chars();
            let letter = letters.next()?;
            if letters.next().is_some() { None } else { Some((letter, id.parse().ok()?)) }
        };
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let open = || -> ort::Result<Session> { Session::builder()?.with_intra_threads(threads)?.commit_from_file(path(LETTERS)) };
        Ok(Self { session: open().map_err(|e| e.to_string())?, ids: tokens.lines().filter_map(letter).collect() })
    }

    /// Letters that the network does not know are left out.
    pub fn spell(&self, text: &str) -> Vec<usize> {
        let plain = text.nfkc().flat_map(char::to_lowercase).nfc();
        plain.filter(|c| text::is_letter(*c)).filter_map(|c| self.ids.get(&c).copied()).collect()
    }

    pub fn listen(&mut self, sound: &[f32]) -> Result<Heard, String> {
        let mean = sound.iter().sum::<f32>() / sound.len() as f32;
        let variance = sound.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / sound.len() as f32;
        let level: Vec<f32> = sound.iter().map(|s| (s - mean) / (variance + 1e-5).sqrt()).collect();
        let mut run = || -> ort::Result<Heard> {
            let outputs = self.session.run(ort::inputs![TensorRef::from_array_view(([1, level.len()], level.as_slice()))?])?;
            let (shape, logits) = outputs[0].try_extract_tensor::<f32>()?;
            let letters = shape[2] as usize;
            let mut frames = logits.to_vec();
            for frame in frames.chunks_exact_mut(letters) {
                let top = frame.iter().copied().fold(f32::MIN, f32::max);
                let all = top + frame.iter().map(|l| (l - top).exp()).sum::<f32>().ln();
                frame.iter_mut().for_each(|l| *l -= all);
            }
            Ok(Heard { frames, letters, samples: sound.len() })
        };
        run().map_err(|e| e.to_string())
    }
}

impl Heard {
    /// Looks for `text` in the whole recording, and returns the sample at which the `first` of its
    /// letters end. None if the recording is too short for it.
    pub fn end(&self, text: &[usize], first: usize) -> Option<usize> {
        const NEVER: f32 = f32::MIN / 2.0;
        // Every letter is a state, with a blank before, between and after them.
        let states: Vec<usize> = (0..2 * text.len() + 1).map(|i| if i % 2 == 1 { text[i / 2] } else { BLANK }).collect();
        let mut best = vec![NEVER; states.len()];
        best[0] = 0.0;
        let mut steps: Vec<u8> = Vec::with_capacity(states.len() * self.frames.len() / self.letters);
        for (t, frame) in self.frames.chunks_exact(self.letters).enumerate() {
            // From the end, because a state depends on those before it.
            let from = steps.len();
            steps.resize(from + states.len(), 0);
            for i in (0..states.len()).rev() {
                let mut step = 0;
                // The path starts in the first blank or in the first letter.
                let mut score = if t == 0 && i > 0 { NEVER } else { best[i] };
                if i >= 1 && best[i - 1] > score {
                    (score, step) = (best[i - 1], 1);
                }
                // A blank between two equal letters keeps them apart.
                if i >= 2 && i % 2 == 1 && states[i] != states[i - 2] && best[i - 2] > score {
                    (score, step) = (best[i - 2], 2);
                }
                best[i] = score + frame[states[i]];
                steps[from + i] = step;
            }
        }
        let last = states.len() - 1;
        let mut state = if last > 0 && best[last - 1] > best[last] { last - 1 } else { last };
        if !(1..=text.len()).contains(&first) || best[state] < NEVER / 2.0 {
            return None;
        }
        // Backwards, to the last frame of the letter.
        let mut frames = self.frames.len() / self.letters;
        let all = frames;
        while state != 2 * first - 1 {
            frames -= 1;
            state -= usize::from(steps[frames * states.len() + state]);
        }
        Some((frames * self.samples / all + LAG).min(self.samples))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames in which one letter each is likely.
    fn heard(letters: &[usize]) -> Heard {
        let frame = |l: &usize| (0..4).map(|i| if i == *l { -0.1 } else { -4.0 }).collect::<Vec<f32>>();
        Heard { frames: letters.iter().flat_map(frame).collect(), letters: 4, samples: letters.len() * SECOND }
    }

    #[test]
    fn finds_the_first_letters_of_a_text() {
        let heard = heard(&[0, 1, 0, 2, 2, 0, 3, 0]);
        assert_eq!(heard.end(&[1, 2, 3], 2), Some(5 * SECOND + LAG));
        assert_eq!(heard.end(&[1, 2, 3], 3), Some(7 * SECOND + LAG));
    }

    #[test]
    fn equal_letters_need_a_pause() {
        assert_eq!(heard(&[1, 0, 1, 1]).end(&[1, 1], 1), Some(SECOND + LAG));
        assert_eq!(heard(&[1, 1]).end(&[1, 1], 2), None, "too short");
        assert_eq!(heard(&[1]).end(&[1], 1), Some(SECOND), "not after the end");
    }
}
