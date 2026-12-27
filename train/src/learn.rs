//! From the recordings of the user to a model file.
use crate::{
    augment::{Surroundings, room},
    batch::{Clip, Corpus},
    export, fit, gpu,
    letters::Letters,
    phrase,
    progress::{Steps, is_stopped, stop_orderly},
    sound::{self, Pool, SECOND},
    work::Work,
};
use any_ascii::any_ascii;
use rand::{SeedableRng, rngs::StdRng};
use sorime::{
    i18n::tr,
    languages,
    models::{self, ENCODER, NOISE, VOICES, Voices},
    wake::{Entry, Stage, Word},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const STEPS: usize = 2500;
const SEED: u64 = 0;
const ROOMS: usize = 256;
/// With fewer recordings of the word the detector would find only those.
const LEAST: usize = 10;
/// Of the sound of other people and of the noise, in percent. The rest calibrates and measures.
const LEARNED: usize = 85;
/// False alarms per hour at the score 0.5.
const PER_HOUR: f32 = 0.5;

/// Every 4th recording is not used here, so that it can tell how well the word is found.
pub fn part(recordings: Vec<PathBuf>, held_out: bool) -> impl Iterator<Item = PathBuf> {
    recordings.into_iter().enumerate().filter(move |(i, _)| (i % 4 == 0) == held_out).map(|(_, path)| path)
}

fn split<T>(mut all: Vec<T>) -> (Vec<T>, Vec<T>) {
    let rest = all.split_off(all.len() * LEARNED / 100);
    (all, rest)
}

fn join(all: Vec<Vec<i16>>) -> Pool<i16> {
    Pool(all.concat())
}

type Sounds = Vec<Vec<i16>>;

/// Noise that the training uses, and noise that it does not.
pub fn noises() -> Result<(Sounds, Sounds), String> {
    let all = sound::noises(models::model(NOISE).expect("a file of the training"))?;
    Ok(split(all.iter().map(|n| sound::to_i16(n)).collect()))
}

/// What people say in one language, for the training and not for it. The word is not in it.
pub fn speech_of(word: &Word, voices: &Voices) -> Result<(Sounds, Sounds), String> {
    let own = voices.language == languages::base(&word.language);
    let all = if own { sound::utterances_without(&voices.training, word)? } else { sound::utterances(&voices.training.sound)? };
    Ok(split(all))
}

/// A recording of the user, and what he read.
fn recording(path: &Path) -> Option<(Vec<f32>, String)> {
    let sound = sound::read(path).filter(|s| !s.is_empty())?;
    Some((sound, fs::read_to_string(path.with_extension("txt")).unwrap_or_default()))
}

/// The recordings of the user, with the word and without it.
fn own(entry: &Entry) -> Result<(Vec<Clip>, Vec<Clip>), String> {
    let mut finder = Letters::open()?;
    let mut end = |sound: &[f32], text: &str, start: &str| -> Result<Option<usize>, String> {
        let (text, first) = (finder.spell(text), finder.spell(start).len());
        Ok(finder.listen(sound)?.find(&text, first).map(|place| place.end))
    };
    let (mut words, mut others) = (Vec::new(), Vec::new());
    for (sound, text) in part(entry.recordings(), false).filter_map(|p| recording(&p)) {
        let word = &entry.word.text;
        if let Some(end) = end(&sound, if text.trim().is_empty() { word } else { &text }, word)? {
            words.push(Clip { sound: sound::to_i16(&sound), end });
        }
    }
    for (sound, text) in part(entry.others(), false).filter_map(|p| recording(&p)) {
        // What follows a similar word matters most.
        let similar = match text.split_once(',') {
            Some((similar, _)) => end(&sound, &text, similar)?,
            None => None,
        };
        others.push(Clip { sound: sound::to_i16(&sound), end: similar.unwrap_or(sound.len()) });
    }
    if words.len() < LEAST {
        return Err(tr("There are too few recordings of the word. Record it more often."));
    }
    Ok((words, others))
}

/// Everything that a training hears, and what it is calibrated with.
fn corpus(entry: &Entry) -> Result<(Corpus, Surroundings), String> {
    let (words, others) = own(entry)?;
    let (mut speech, mut other_speech, mut talk) = (Vec::new(), Vec::new(), Vec::new());
    for voices in VOICES {
        let (learned, other) = speech_of(&entry.word, voices)?;
        if voices.language == languages::base(&entry.word.language) {
            talk = learned.iter().map(|s| loud(s)).collect();
        }
        speech.extend(learned);
        other_speech.extend(other);
    }
    let (noise, other_noise) = noises()?;
    let mut rng = StdRng::seed_from_u64(2);
    let mut rooms = || (0..ROOMS).map(|_| room(&mut rng)).collect();
    let around = Surroundings { rooms: rooms(), noise: join(noise), speech: join(speech) };
    let other = Surroundings { rooms: rooms(), noise: join(other_noise), speech: join(other_speech) };
    eprintln!(
        "{} recordings of the word, {} without it, {} sentences of others, {:.1} h of speech, {:.1} h of noise",
        words.len(),
        others.len(),
        talk.len(),
        around.speech.0.len() as f32 / 3600.0 / SECOND as f32,
        around.noise.0.len() as f32 / 3600.0 / SECOND as f32
    );
    Ok((Corpus { words, others, talk, around }, other))
}

/// With the highest peak that is possible.
fn loud(sound: &[i16]) -> Vec<i16> {
    let peak = sound.iter().map(|s| s.unsigned_abs()).max().unwrap_or_default().max(1);
    sound.iter().map(|s| (i32::from(*s) * 32767 / i32::from(peak)) as i16).collect()
}

/// Goes on from where it was stopped. `parts` divides the memory that a step needs.
pub fn learn(entry: &Entry, work: &Work, parts: usize) -> Result<(), String> {
    if work.model().exists() {
        return Ok(());
    }
    let device = gpu::choose()?;
    let (corpus, other) = corpus(entry)?;
    let network = phrase::load(&models::model(ENCODER).expect("a file of the training").path())?;
    let spelled = any_ascii(&entry.word.text);
    let start = phrase::bake(network, if spelled.is_empty() { &entry.word.text } else { &spelled });
    let mut steps: Option<Steps> = None;
    let each = |done: usize, loss: f32| {
        if done.is_multiple_of(500) {
            eprintln!("step {done} loss {loss:.4}");
        }
        // From here on there is something to save.
        stop_orderly(true);
        steps.get_or_insert_with(|| Steps::new(Stage::Train, done as u64 - 1, STEPS as u64)).show(done as u64);
        !is_stopped()
    };
    let Some(trained) = fit::train(&start, &corpus, (STEPS, SEED, parts), &device, &work.learned(), each)? else { return Ok(()) };
    stop_orderly(false);
    let zero = fit::calibrate(&trained, &other, PER_HOUR, &device)?;
    let new = work.model().with_extension("new");
    fs::write(&new, export::onnx(&trained, zero)).and_then(|()| fs::rename(new, work.model())).map_err(|e| e.to_string())
}
