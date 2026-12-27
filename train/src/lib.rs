//! Trains a wake word on this computer. The word and the recordings of the user stay here; only the
//! files in `sorime::models` are downloaded.
pub mod augment;
pub mod batch;
pub mod export;
pub mod fit;
pub mod gpu;
pub mod learn;
pub mod letters;
pub mod measure;
pub mod net;
pub mod phrase;
pub mod progress;
mod resample;
pub mod sound;
pub mod work;

use sorime::i18n::tr;

pub fn too_little_memory() -> String {
    tr("The graphics card has too little free memory. Close other programs that use it, and start the training again to continue.")
}
