//! Finds wake words. For `sorime-wake`, which listens, and `sorime-train`, which measures.

mod detector;
mod listener;

pub use detector::{CHUNK, Detector};
pub use listener::Listener;
use sorime::wake::RATE;

/// Pieces after a detection in which there is no other one.
const REST: usize = 2 * RATE as usize / CHUNK;

/// How often a recording with these scores is taken for the word, as `Listener` does.
pub fn hits(scores: &[f32], threshold: f32) -> usize {
    let (mut hits, mut next) = (0, 0);
    for (piece, _) in scores.iter().enumerate().filter(|(_, score)| **score >= threshold) {
        if piece >= next {
            hits += 1;
            next = piece + REST;
        }
    }
    hits
}
