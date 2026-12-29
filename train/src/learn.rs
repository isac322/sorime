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
    sentences::sentences,
    wake::{Entry, Said, Stage, Word},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const STEPS: usize = 2500;
const ROOMS: usize = 256;
/// With fewer recordings of a kind the detector would know only those.
const LEAST: usize = 10;
/// Of the sound of other people and of the noise, in percent. The rest calibrates and measures.
const LEARNED: usize = 85;
/// False alarms per hour at the score 0.5.
const PER_HOUR: f32 = 0.5;

/// Every 4th recording is not used here, so that it can tell how well the word is found.
fn part(recordings: Vec<PathBuf>, held_out: bool) -> impl Iterator<Item = PathBuf> {
    recordings.into_iter().enumerate().filter(move |(i, _)| (i % 4 == 0) == held_out).map(|(_, path)| path)
}

fn split<T>(mut all: Vec<T>) -> (Vec<T>, Vec<T>) {
    let rest = all.split_off(all.len() * LEARNED / 100);
    (all, rest)
}

type Sounds = Vec<Vec<i16>>;

/// Noise that the training uses, and noise that it does not.
pub fn noises() -> Result<(Sounds, Sounds), String> {
    Ok(split(sound::noises(models::model(NOISE).expect("a file of the training"))?))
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
    Some((sound, fs::read_to_string(path.with_extension("txt")).ok()?))
}

/// What is said in `sound` from the sample `from` on, without the silence around it. None if that is less than
/// a short word.
fn speech_from(sound: &[f32], from: usize) -> Option<Vec<i16>> {
    const SHORTEST: usize = SECOND * 4 / 10;
    /// Around the speech, for its quiet first and last sounds.
    const KEPT: usize = SECOND / 20;
    let sound = sound.get(from..)?;
    let audible = sound::peak(sound) * 0.05;
    let first = sound.iter().position(|s| s.abs() > audible)?.saturating_sub(KEPT);
    let last = sound.iter().rposition(|s| s.abs() > audible)? + KEPT;
    let speech = &sound[first..last.min(sound.len())];
    (speech.len() >= SHORTEST).then(|| sound::to_i16(speech))
}

/// The recordings of the user.
pub struct Own {
    /// With the word and without it.
    pub words: Vec<Clip>,
    pub others: Vec<Clip>,
    /// Everything he says besides the word and similar ones, also after them.
    pub talk: Vec<Vec<i16>>,
}

/// The recordings that the training uses, or those that it does not.
pub fn own(entry: &Entry, held_out: bool) -> Result<Own, String> {
    /// The end of a word is not found exactly.
    const UNSURE: usize = SECOND / 10;
    let mut finder = Letters::open()?;
    let mut end = |sound: &[f32], text: &str, start: &str| -> Result<Option<usize>, String> {
        let (text, first) = (finder.spell(text), finder.spell(start).len());
        Ok(finder.listen(sound)?.end(&text, first))
    };
    let recorded = |said| part(entry.recordings(said), held_out).filter_map(|p| recording(&p));
    let (mut words, mut others, mut talk) = (Vec::new(), Vec::new(), Vec::new());
    for (sound, text) in recorded(Said::Word) {
        let word = &entry.word.text;
        if let Some(end) = end(&sound, &text, word)? {
            if text != *word {
                talk.extend(speech_from(&sound, end + UNSURE));
            }
            words.push(Clip { sound: sound::to_i16(&sound), end });
        }
    }
    for (sound, text) in recorded(Said::Other) {
        let mut clip = Clip { sound: sound::to_i16(&sound), end: sound.len() };
        if sentences(&entry.word.language).contains(&text.as_str()) {
            talk.extend(speech_from(&sound, 0));
        } else if let Some((similar, _)) = text.split_once(',')
            && let Some(end) = end(&sound, &text, similar)?
        {
            // What follows a similar word matters most.
            clip.end = end;
            talk.extend(speech_from(&sound, end + UNSURE));
        }
        others.push(clip);
    }
    talk.extend(recorded(Said::Talk).filter_map(|(sound, _)| speech_from(&sound, 0)));
    Ok(Own { words, others, talk })
}

/// Everything that a training hears, and what it is calibrated with.
fn corpus(entry: &Entry) -> Result<(Corpus, Surroundings), String> {
    let Own { words, others, talk: own_talk } = own(entry, false)?;
    if words.len().min(others.len()).min(own_talk.len()) < LEAST {
        return Err(tr("There are too few recordings. Record more of each part."));
    }
    let own_talk: Vec<_> = own_talk.iter().map(|s| loud(s)).collect();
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
    let around = Surroundings { rooms: rooms(), noise: Pool(noise.concat()), speech: Pool(speech.concat()) };
    let other = Surroundings { rooms: rooms(), noise: Pool(other_noise.concat()), speech: Pool(other_speech.concat()) };
    eprintln!(
        "{} recordings of the word, {} without it, {} pieces of everyday talk ({} s), {} sentences of others, {:.1} h of speech, {:.1} h of noise",
        words.len(),
        others.len(),
        own_talk.len(),
        own_talk.iter().map(Vec::len).sum::<usize>() / SECOND,
        talk.len(),
        around.speech.0.len() as f32 / 3600.0 / SECOND as f32,
        around.noise.0.len() as f32 / 3600.0 / SECOND as f32
    );
    Ok((Corpus { words, others, own_talk, talk, around }, other))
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
    let Some(trained) = fit::train(&start, &corpus, (STEPS, parts), &device, &work.learned(), each)? else { return Ok(()) };
    stop_orderly(false);
    let zero = fit::calibrate(&trained, &other, PER_HOUR, &device)?;
    let new = work.model().with_extension("new");
    fs::write(&new, export::onnx(&trained, zero)).and_then(|()| fs::rename(new, work.model())).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_talk_is_what_follows_the_word() {
        let said = |seconds: f32, loudness: f32| vec![loudness; (seconds * SECOND as f32) as usize];
        // The word, a pause, a sentence and silence.
        let sound = [said(1.0, 0.8), said(0.3, 0.001), said(2.0, 0.4), said(0.9, 0.001)].concat();
        let talk = speech_from(&sound, SECOND).unwrap();
        assert!(talk.len().abs_diff(2 * SECOND) <= SECOND / 10, "{}", talk.len());
        assert!(talk.iter().all(|s| *s < 16_000), "nothing of the word");
        assert_eq!(speech_from(&sound[..SECOND + SECOND / 4], SECOND), None, "too short");
        assert_eq!(speech_from(&sound, sound.len() + 1), None, "the word ends with the recording");
    }
}
