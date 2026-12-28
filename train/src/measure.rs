//! Chooses the thresholds of a new model and counts what it finds, with sound that the training
//! did not use. Then the model is put into use.
use crate::{
    augment::{Other, Recipe, room},
    learn::{noises, part, speech_of},
    progress::{Steps, stop_orderly},
    sound::{self, SECOND, peak, to_f32},
    work::Work,
};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use sorime::{
    i18n::tr,
    models::{self, VOICES},
    wake::{Entry, Measured, Stage, Trained},
};
use sorime_wake::{Detector, Verifier, hits};
use std::{fs, time::SystemTime};

/// False alarms per hour of speech that a threshold may cause before the second look.
const PER_HOUR: f32 = 0.5;
/// Part of the tests with the word that the second look may lose.
const LOST: f32 = 0.02;
/// The second look gives slightly different results for the same sound.
const UNSTEADY: f32 = 0.3;
/// Loudest sample of a clip.
const LEVEL: f32 = 0.4;

struct Test {
    kind: Find,
    sound: Vec<f32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Find {
    /// Speech that chooses the threshold.
    Tune,
    /// The word in recordings that the training used. They choose the margin.
    Learned,
    /// Recordings of the user that it did not use: with the word, and without it.
    Word,
    NotWord,
    /// Other people, and noise.
    Other,
}

fn level(sound: &mut [f32], to: f32) {
    let gain = to / (peak(sound) + 1e-6);
    sound.iter_mut().for_each(|s| *s *= gain);
}

/// With silence around it.
fn alone(sound: &[f32]) -> Vec<f32> {
    let mut all = vec![0.0; SECOND];
    all.extend_from_slice(sound);
    level(&mut all, LEVEL);
    all.resize(all.len() + SECOND, 0.0);
    all
}

/// The parts of a minute in which speech was joined.
fn minutes(all: impl Iterator<Item = Vec<f32>>) -> Vec<Vec<f32>> {
    let mut minutes = vec![Vec::new()];
    for mut one in all {
        level(&mut one, LEVEL);
        if minutes.last().is_some_and(|m| m.len() >= 60 * SECOND) {
            minutes.push(Vec::new());
        }
        minutes.last_mut().expect("there is one").extend(one);
    }
    minutes
}

/// Clean, far away, in a room, with noise and with another person who talks.
fn places(sound: &[f32], rng: &mut StdRng, noise: &[i16], talk: &[i16]) -> Vec<Vec<f32>> {
    let clean = alone(sound);
    let mut other = |all: &[i16], below| {
        let start = rng.random_range(0..=all.len().saturating_sub(clean.len()));
        Some(Other { sound: to_f32(&all[start..]).into_iter().take(clean.len()).collect(), below })
    };
    let (noise, talk) = (other(noise, 10.0), other(talk, 10.0));
    let rooms = [room(rng)];
    let decibels = |amplitude: f32| 20.0 * amplitude.log10();
    let plain = Recipe { level: decibels(LEVEL), ..Recipe::default() };
    let recipes = [
        Recipe { level: decibels(LEVEL * 0.03), ..plain.clone() },
        Recipe { room: Some(0), ..plain.clone() },
        Recipe { noise, ..plain.clone() },
        Recipe { noise: talk, ..plain },
    ];
    let mut all: Vec<_> = recipes.iter().map(|r| r.apply(clean.clone(), &rooms)).collect();
    all.push(clean);
    all
}

fn tests(entry: &Entry) -> Result<Vec<Test>, String> {
    let own = models::voices(&entry.word.language).ok_or_else(|| tr("No wake word can be trained in this language."))?;
    let (_, noise) = noises()?;
    let speech = sound::utterances_without(&own.measuring, &entry.word)?;
    let (tune, speech) = speech.split_at(speech.len() / 2);
    // One language alone is too little to tell how often something happens in an hour.
    let mut tune = tune.to_vec();
    for voices in VOICES {
        tune.extend(speech_of(&entry.word, voices)?.1);
    }
    let all_noise = noise.concat();
    let mut rng = StdRng::seed_from_u64(3);
    let mut tests = Vec::new();
    let mut add = |kind, sounds: Vec<Vec<f32>>| tests.extend(sounds.into_iter().map(|sound| Test { kind, sound }));
    for (kind, recordings, held_out) in [(Find::Learned, entry.recordings(), false), (Find::Word, entry.recordings(), true), (Find::NotWord, entry.others(), true)] {
        // The second look hears worse in noise, and has to be measured by that.
        for (i, sound) in part(recordings, held_out).filter_map(|path| sound::read(&path)).enumerate() {
            add(kind, places(&sound, &mut rng, &all_noise, &speech[i % speech.len()]));
        }
    }
    add(Find::Tune, minutes(tune.iter().map(|s| to_f32(s))));
    add(Find::Other, minutes(speech.iter().chain(&noise).map(|s| to_f32(s))));
    Ok(tests)
}

/// The value that all but `part` of the values reach.
fn reached(mut values: Vec<f32>, part: f32) -> Option<f32> {
    values.sort_unstable_by(f32::total_cmp);
    values.get((values.len() as f32 * part) as usize).copied()
}

pub fn measure(mut entry: Entry, work: Work) -> Result<(), String> {
    let error = |e: std::io::Error| e.to_string();
    let tests = tests(&entry)?;
    let mut steps = Steps::new(Stage::Measure, 0, 2 * tests.len() as u64);
    let mut detectors: Vec<_> = (0..rayon::current_num_threads()).map(|_| Detector::open(&work.model())).collect::<Result<_, _>>()?;
    let mut scores = Vec::new();
    for part in tests.chunks(detectors.len()) {
        let part: Result<Vec<_>, _> = detectors.par_iter_mut().zip(part).map(|(detector, test)| detector.scores(&test.sound)).collect();
        scores.extend(part?);
        steps.show(scores.len() as u64);
    }
    let of = |kinds: &'static [Find]| tests.iter().zip(&scores).filter(|(t, _)| kinds.contains(&t.kind));
    let hours = |kind| of(kind).map(|(t, _)| t.sound.len()).sum::<usize>() as f32 / 3600.0 / SECOND as f32;
    let alarms = |threshold| of(&[Find::Tune]).map(|(_, s)| hits(s, threshold).len()).sum::<usize>() as f32;
    let allowed = (PER_HOUR * hours(&[Find::Tune])).round();
    let threshold = (30..95).map(|t| t as f32 / 100.0).find(|t| alarms(*t) <= allowed).unwrap_or(0.95);

    let mut verifier = Verifier::open(&entry.word)?;
    let mut margins = Vec::new();
    for (i, (test, scores)) in tests.iter().zip(&scores).enumerate() {
        let hits = hits(scores, threshold);
        margins.push(match &mut verifier {
            Some(verifier) => hits.into_iter().map(|hit| verifier.margin(&test.sound, hit)).collect::<Result<Vec<_>, _>>()?,
            // Without a second look every hit counts.
            None => vec![f32::MAX; hits.len()],
        });
        steps.show((tests.len() + i + 1) as u64);
    }
    let learned = tests.iter().zip(&margins).filter(|(t, _)| t.kind == Find::Learned).filter_map(|(_, m)| m.first().copied()).collect();
    let margin = reached(learned, LOST).map(|m| m - UNSTEADY).filter(|_| verifier.is_some());

    let found = |kind| {
        let all: Vec<usize> =
            tests.iter().zip(&margins).filter(|(t, _)| t.kind == kind).map(|(_, m)| m.iter().filter(|m| margin.is_none_or(|limit| **m >= limit)).count()).collect();
        (all.iter().filter(|n| **n > 0).count(), all.len(), all.iter().sum::<usize>())
    };
    let (own_found, own_total, _) = found(Find::Word);
    let (others_found, others_total, _) = found(Find::NotWord);
    let measured = Measured {
        own_found: own_found as u32,
        own_total: own_total as u32,
        others_found: others_found as u32,
        others_total: others_total as u32,
        false_alarms: found(Find::Other).2 as u32,
        hours: f64::from(hours(&[Find::Other])),
    };
    eprintln!("tuned with {:.1} h, threshold {threshold} margin {margin:?} {measured:?}", hours(&[Find::Tune]));
    if own_found == 0 {
        return Err(tr("The trained model does not find the word. Start the training again, or choose another word."));
    }
    stop_orderly(true);
    let seconds = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    let model = format!("{seconds}.onnx");
    fs::rename(work.model(), entry.dir.join(&model)).map_err(error)?;
    entry.finish(Trained { model, threshold, margin, measured }).map_err(error)?;
    work.remove().map_err(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_margin_loses_only_the_worst() {
        let values = (0..100).map(|v| v as f32).rev().collect();
        assert_eq!(reached(values, LOST), Some(2.0));
        assert_eq!(reached(Vec::new(), LOST), None);
    }
}
