//! Finds wake words. For `sorime-wake`, which listens, and `sorime-train`, which measures.

mod detector;
mod listener;
mod verifier;

pub use detector::{CHUNK, Detector};
pub use listener::{Heard, Listener};
pub use verifier::{TAIL, Verifier};
use verifier::WINDOW;

/// The samples at which a recording with these scores is taken for the word, as `Listener` does.
pub fn hits(scores: &[f32], threshold: f32) -> Vec<usize> {
    let mut hits: Vec<usize> = Vec::new();
    for at in scores.iter().zip(1..).filter(|(score, _)| **score >= threshold).map(|(_, piece)| piece * CHUNK) {
        if hits.last().is_none_or(|last| at - last >= WINDOW) {
            hits.push(at);
        }
    }
    hits
}
