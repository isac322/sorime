//! Puts together what one step of the training hears. Every step depends only on its number, so
//! that a training that was stopped goes on exactly as it would have.
use crate::{
    augment::{Recipe, Surroundings},
    sound::{SECOND, peak, to_f32},
};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use sorime_wake::CHUNK as FRAME;

/// Samples of a clip that the network hears, and how many of its last frames are scored.
pub const WINDOW: usize = 32 * FRAME;
pub const SCORED: usize = 8;

/// Clips of each kind in a step.
const WORD: usize = 64;
/// Sentences without the word that end near the end of the window.
const OTHERS: usize = 48;
/// Everyday talk of the user, as often as the word. With less of it the detector learned that his voice alone
/// is the word, and short pieces of any sentence set it off.
const OWN_TALK: usize = 64;
const SPEECH: usize = 80;
const NOISE: usize = 32;
pub const CLIPS: usize = WORD + OTHERS + OWN_TALK + SPEECH + NOISE;
/// Of the sentences without the word, those by other people. Near misses alone made music and noise
/// set the detector off.
const OTHER_SPEECH: f64 = 0.75;

/// Frames that end up to this many samples after the word belong to it.
const AFTER: usize = SECOND / 2;
/// Frames that end closer than this to the end of the word teach nothing.
const BEFORE: usize = SECOND / 4;

pub struct Clip {
    pub sound: Vec<i16>,
    /// Where the word ends, or without it the speech.
    pub end: usize,
}

pub struct Corpus {
    /// By the user, with the word and without it.
    pub words: Vec<Clip>,
    pub others: Vec<Clip>,
    /// By the user: speech without the word and without words like it.
    pub own_talk: Vec<Vec<i16>>,
    /// By other people, in the language of the word.
    pub talk: Vec<Vec<i16>>,
    pub around: Surroundings,
}

pub struct Batch {
    pub sound: Vec<f32>,
    /// 1 for the frames after the word.
    pub labels: Vec<f32>,
    /// How much a frame counts.
    pub weights: Vec<f32>,
}

/// Faster or slower by up to a fifth, in seven of ten clips.
fn change_speed(rng: &mut StdRng, sound: Vec<f32>, end: usize) -> (Vec<f32>, usize) {
    if !rng.random_bool(0.7) || sound.is_empty() {
        return (sound, end);
    }
    let factor: f64 = rng.random_range(0.8..1.2);
    let length = ((sound.len() as f64 / factor) as usize).max(1);
    let last = sound.len() - 1;
    let sample = |i: usize| {
        let at = i as f64 * factor;
        let before = (at as usize).min(last);
        let (a, b) = (sound[before], sound[(before + 1).min(last)]);
        a + (b - a) * (at - before as f64) as f32
    };
    ((0..length).map(sample).collect(), length.min((end as f64 / factor) as usize))
}

/// The part of `sound` that is heard when its sample `end` is at `at` in the window.
fn place(sound: &[f32], end: usize, at: isize) -> Vec<f32> {
    let mut window = vec![0.0; WINDOW];
    let start = at - end as isize;
    let from = (-start).max(0) as usize;
    let to = start.max(0) as usize;
    if from < sound.len() && to < WINDOW {
        let length = (sound.len() - from).min(WINDOW - to);
        window[to..to + length].copy_from_slice(&sound[from..from + length]);
    }
    window
}

impl Corpus {
    /// Half of the clips are in the middle of talking.
    fn say(&self, rng: &mut StdRng, clip: &Clip) -> (Vec<f32>, usize) {
        let sound = to_f32(&clip.sound);
        if rng.random_bool(0.5) {
            return change_speed(rng, sound, clip.end);
        }
        let talk = &self.talk[rng.random_range(0..self.talk.len())];
        // Without the silence after it.
        let spoken = talk.iter().rposition(|s| s.unsigned_abs() > 1600).map_or(0, |i| (i + SECOND / 20).min(talk.len()));
        let length = (rng.random_range(0.4..2.0) * SECOND as f32) as usize;
        let loudness = peak(&sound);
        let mut all: Vec<f32> = to_f32(&talk[spoken.saturating_sub(length)..spoken]);
        all.iter_mut().for_each(|s| *s *= loudness);
        all.resize(all.len() + (rng.random_range(0.0..0.4) * SECOND as f32) as usize, 0.0);
        let end = all.len() + clip.end;
        all.extend(sound);
        change_speed(rng, all, end)
    }

    /// A piece of everyday talk as short as a word with silence before it, or pieces that fill the window.
    fn chat(&self, rng: &mut StdRng) -> Vec<f32> {
        /// So that a cut does not click.
        const FADE: usize = SECOND / 100;
        let short = rng.random_bool(0.5);
        let longest = if short { 1.0 } else { 2.5 };
        let mut sound = Vec::new();
        loop {
            let all = &self.own_talk[rng.random_range(0..self.own_talk.len())];
            let length = ((rng.random_range(0.4..longest) * SECOND as f32) as usize).min(all.len());
            let start = rng.random_range(0..=all.len() - length);
            let mut piece = to_f32(&all[start..start + length]);
            for i in 0..FADE.min(length / 2) {
                let gain = i as f32 / FADE as f32;
                piece[i] *= gain;
                piece[length - 1 - i] *= gain;
            }
            sound.extend(piece);
            // It can become shorter by a fifth.
            if short || sound.len() > WINDOW * 5 / 4 {
                break;
            }
        }
        let end = sound.len();
        let (sound, end) = change_speed(rng, sound, end);
        let after = if short { rng.random_range(0..SECOND * 6 / 5) } else { 0 };
        place(&sound, end, (WINDOW - after) as isize)
    }

    /// The sound of a clip before it is mixed with others, and where the word ends in it.
    fn clip(&self, rng: &mut StdRng, row: usize) -> (Vec<f32>, Option<usize>) {
        const OWN_TALK_FROM: usize = WORD + OTHERS;
        const SPEECH_FROM: usize = OWN_TALK_FROM + OWN_TALK;
        const NOISE_FROM: usize = SPEECH_FROM + SPEECH;
        let seconds = |s: f32| (s * SECOND as f32) as isize;
        match row {
            0..WORD => {
                let clip = &self.words[rng.random_range(0..self.words.len())];
                let (sound, end) = self.say(rng, clip);
                let at = WINDOW as isize - seconds(rng.random_range(0.0..0.6));
                (place(&sound, end, at), Some(at as usize))
            }
            WORD..OWN_TALK_FROM => {
                let (sound, end) = if rng.random_bool(OTHER_SPEECH) {
                    let talk = to_f32(&self.talk[rng.random_range(0..self.talk.len())]);
                    let end = talk.len();
                    change_speed(rng, talk, end)
                } else {
                    let clip = &self.others[rng.random_range(0..self.others.len())];
                    self.say(rng, clip)
                };
                (place(&sound, end, WINDOW as isize - seconds(rng.random_range(-0.3..1.2))), None)
            }
            OWN_TALK_FROM..SPEECH_FROM => (self.chat(rng), None),
            SPEECH_FROM..NOISE_FROM => (to_f32(self.around.speech.piece(rng, WINDOW)), None),
            _ => (vec![0.0; WINDOW], None),
        }
    }

    /// `progress` is the finished part of the training.
    pub fn batch(&self, step: usize, progress: f32) -> Batch {
        let rows: Vec<_> = (0..CLIPS)
            .into_par_iter()
            .map(|row| {
                let mut rng = StdRng::seed_from_u64((step as u64) << 16 ^ row as u64);
                let (sound, word) = self.clip(&mut rng, row);
                let recipe = Recipe::new(&mut rng, &self.around, WINDOW, row >= CLIPS - NOISE);
                (recipe.apply(sound, &self.around.rooms), word)
            })
            .collect();
        let mut batch = Batch { sound: Vec::with_capacity(CLIPS * WINDOW), labels: Vec::new(), weights: Vec::new() };
        // False alarms cost more and more.
        let other = 1.0 + 3.0 * progress;
        for (sound, word) in rows {
            batch.sound.extend(sound);
            for (label, weight) in marks(word) {
                batch.labels.push(label);
                batch.weights.push(if label > 0.0 { weight } else { weight * other });
            }
        }
        batch
    }
}

/// Label and weight of the scored frames of a clip.
fn marks(word: Option<usize>) -> [(f32, f32); SCORED] {
    std::array::from_fn(|i| {
        let frame = WINDOW - (SCORED - 1 - i) * FRAME;
        match word {
            Some(end) if frame >= end && frame <= end + AFTER => (1.0, 1.0),
            Some(end) if frame + BEFORE >= end => (0.0, 0.0),
            _ => (0.0, 1.0),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_right_after_the_word_belong_to_it() {
        let end = WINDOW - 4 * FRAME;
        // The frames end 7 to 0 frames before the end of the window.
        assert_eq!(marks(Some(end)).map(|m| m.0), [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        assert_eq!(marks(Some(end)).map(|m| m.1), [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        // Far before the word it was not said yet, and long after it is over.
        assert_eq!(marks(Some(WINDOW))[0], (0.0, 1.0));
        assert_eq!(marks(Some(WINDOW - 7 * FRAME))[7], (0.0, 0.0));
        assert_eq!(marks(None), [(0.0, 1.0); SCORED]);
    }

    #[test]
    fn the_end_of_a_clip_is_where_it_was_put() {
        let sound: Vec<f32> = (0..WINDOW * 2).map(|i| i as f32).collect();
        assert_eq!(place(&sound, 50_000, 30_000)[30_000], 50_000.0);
        assert_eq!(place(&sound[..100], 50, 60)[..12], [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(place(&sound[..100], 100, WINDOW as isize + 200), vec![0.0; WINDOW]);
    }
}
