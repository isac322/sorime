//! Chooses the threshold of a new model and counts what it finds, with sound that the training
//! did not use. Then the model is put into use.
use crate::{
    augment::{Other, Recipe, room},
    learn::{Own, noises, own, speech_of},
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
use sorime_wake::{Detector, hits};
use std::{fs, time::SystemTime};

/// False alarms per hour of speech that a threshold may cause.
const PER_HOUR: f32 = 0.5;
/// Part of the tests with everyday talk of the user that a threshold may fail.
const TALK_FAILS: f32 = 0.01;
/// The training puts 0.5 where false alarms are rare enough. The word scores far higher.
const THRESHOLDS: std::ops::Range<u8> = 50..95;
/// Loudest sample of a clip.
const LEVEL: f32 = 0.4;

struct Test {
    kind: Find,
    sound: Vec<f32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Find {
    /// Speech of other people and of the user that chooses the threshold.
    Tune,
    TuneTalk,
    /// Recordings of the user that it did not use: with the word, without it, and everyday talk.
    Word,
    NotWord,
    Talk,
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

/// Pieces as short as a word, each with silence around it.
fn pieces(talk: &[f32]) -> Vec<Vec<f32>> {
    const LENGTH: usize = SECOND * 6 / 10;
    let audible = peak(talk) * 0.3;
    let starts = (0..=talk.len().saturating_sub(LENGTH)).step_by(LENGTH / 2);
    starts.map(|s| &talk[s..talk.len().min(s + LENGTH)]).filter(|piece| peak(piece) > audible).map(alone).collect()
}

/// The lowest threshold at which other people set the detector off at most `alarms` times, and
/// the talk of the user in at most `fails` of its tests.
fn choose(others: &[&[f32]], alarms: usize, talk: &[&[f32]], fails: usize) -> f32 {
    let fits =
        |t: &f32| others.iter().map(|s| hits(s, *t)).sum::<usize>() <= alarms && talk.iter().filter(|s| hits(s, *t) > 0).count() <= fails;
    THRESHOLDS.map(|t| f32::from(t) / 100.0).find(fits).unwrap_or(f32::from(THRESHOLDS.end) / 100.0)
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
    let mut other = |all: &[i16]| {
        let start = rng.random_range(0..=all.len().saturating_sub(clean.len()));
        let end = all.len().min(start + clean.len());
        Some(Other { sound: to_f32(&all[start..end]), below: 10.0 })
    };
    let (noise, talk) = (other(noise), other(talk));
    let rooms = [room(rng)];
    let decibels = |amplitude: f32| 20.0 * amplitude.log10();
    let plain = || Recipe { level: decibels(LEVEL), ..Recipe::default() };
    let recipes = [
        Recipe { level: decibels(LEVEL * 0.03), ..plain() },
        Recipe { room: Some(0), ..plain() },
        Recipe { noise, ..plain() },
        Recipe { noise: talk, ..plain() },
    ];
    let mut all: Vec<_> = recipes.iter().map(|r| r.apply(clean.clone(), &rooms)).collect();
    all.push(clean);
    all
}

fn tests(entry: &Entry) -> Result<Vec<Test>, String> {
    let voices = models::voices(&entry.word.language).ok_or_else(|| tr("No wake word can be trained in this language."))?;
    let (_, noise) = noises()?;
    let speech = sound::utterances_without(&voices.measuring, &entry.word)?;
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
    let Own { words, others, talk } = own(entry, true)?;
    for (kind, clips) in [(Find::Word, words), (Find::NotWord, others)] {
        for (i, clip) in clips.iter().enumerate() {
            add(kind, places(&to_f32(&clip.sound), &mut rng, &all_noise, &speech[i % speech.len()]));
        }
    }
    for (i, sound) in talk.iter().map(|s| to_f32(s)).enumerate() {
        // What chose the threshold cannot tell how good it is.
        let kind = if i % 2 == 0 { Find::TuneTalk } else { Find::Talk };
        add(kind, places(&sound, &mut rng, &all_noise, &speech[i % speech.len()]));
        add(kind, pieces(&sound));
    }
    add(Find::Tune, minutes(tune.iter().map(|s| to_f32(s))));
    add(Find::Other, minutes(speech.iter().chain(&noise).map(|s| to_f32(s))));
    Ok(tests)
}

pub fn measure(mut entry: Entry, work: Work) -> Result<(), String> {
    let error = |e: std::io::Error| e.to_string();
    let tests = tests(&entry)?;
    let mut steps = Steps::new(Stage::Measure, 0, tests.len() as u64);
    let mut detectors: Vec<_> = (0..rayon::current_num_threads()).map(|_| Detector::open(&work.model())).collect::<Result<_, _>>()?;
    let mut scores = Vec::new();
    for part in tests.chunks(detectors.len()) {
        let part: Result<Vec<_>, _> = detectors.par_iter_mut().zip(part).map(|(detector, test)| detector.scores(&test.sound)).collect();
        scores.extend(part?);
        steps.show(scores.len() as u64);
    }
    let of = |kind: Find| tests.iter().zip(&scores).filter(move |(t, _)| t.kind == kind);
    let hours = |kind| of(kind).map(|(t, _)| t.sound.len()).sum::<usize>() as f32 / 3600.0 / SECOND as f32;
    let scores_of = |kind| of(kind).map(|(_, s)| &s[..]).collect::<Vec<_>>();
    let (tune, talk) = (scores_of(Find::Tune), scores_of(Find::TuneTalk));
    let threshold = choose(&tune, (PER_HOUR * hours(Find::Tune)).round() as usize, &talk, (TALK_FAILS * talk.len() as f32) as usize);

    let found = |kind| {
        let all: Vec<usize> = of(kind).map(|(_, s)| hits(s, threshold)).collect();
        (all.iter().filter(|n| **n > 0).count(), all.len(), all.iter().sum::<usize>())
    };
    let (own_found, own_total, _) = found(Find::Word);
    let (others_found, others_total, _) = found(Find::NotWord);
    let (talk_found, talk_total, _) = found(Find::Talk);
    let measured = Measured {
        own_found: own_found as u32,
        own_total: own_total as u32,
        others_found: others_found as u32,
        others_total: others_total as u32,
        talk_found: talk_found as u32,
        talk_total: talk_total as u32,
        false_alarms: found(Find::Other).2 as u32,
        hours: f64::from(hours(Find::Other)),
    };
    eprintln!("tuned with {:.1} h, threshold {threshold} {measured:?}", hours(Find::Tune));
    if own_found == 0 {
        return Err(tr("The trained model does not find the word. Start the training again, or choose another word."));
    }
    stop_orderly(true);
    let seconds = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    let model = format!("{seconds}.onnx");
    fs::rename(work.model(), entry.dir.join(&model)).map_err(error)?;
    entry.finish(Trained { model, threshold, measured }).map_err(error)?;
    work.remove().map_err(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inv13_the_talk_of_the_user_raises_the_threshold_that_others_allow() {
        let (quiet, once, talk) = ([0.1; 40], [0.6; 1], [0.1, 0.72, 0.1]);
        assert_eq!(choose(&[&quiet], 0, &[&quiet], 0), 0.5);
        assert_eq!(choose(&[&quiet, &once], 1, &[&quiet], 0), 0.5, "rare enough");
        assert_eq!(choose(&[&quiet, &once], 0, &[&quiet], 0), 0.61);
        assert_eq!(choose(&[&quiet], 0, &[&quiet, &talk], 0), 0.73);
        assert_eq!(choose(&[&quiet], 0, &[&[1.0]], 0), 0.95, "never above");
    }

    #[test]
    fn pieces_of_talk_leave_out_its_pauses() {
        let talk = [vec![0.5; SECOND], vec![0.001; 2 * SECOND], vec![0.5; SECOND]].concat();
        let all = pieces(&talk);
        assert!((6..=9).contains(&all.len()), "{}", all.len());
        assert!(all.iter().all(|p| p.len() == 2 * SECOND + SECOND * 6 / 10 && (peak(p) - LEVEL).abs() < 1e-3));
    }
}
