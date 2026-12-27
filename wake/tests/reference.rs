//! Compares with values from another implementation, which are not in the repository, because they
//! are about somebody's voice. `SORIME_WAKE_REFERENCE` is a directory with `word.toml`,
//! `model.onnx`, `audio.f32`, `scores.f32` and `ref.json` with the detections in seconds and their
//! margins. The margins are only comparable for the model that is not quantized: rounding errors
//! in its input change those of the other one by several tenths. It has to be in `XDG_DATA_HOME`.
use sorime_wake::{CHUNK, Detector, TAIL, Verifier};
use std::{env, fs, path::PathBuf};

#[test]
fn scores_and_margins_are_those_of_the_reference() {
    let Some(dir) = env::var_os("SORIME_WAKE_REFERENCE").map(PathBuf::from) else {
        eprintln!("skipped: SORIME_WAKE_REFERENCE is not set");
        return;
    };
    let floats = |name: &str| -> Vec<f32> { fs::read(dir.join(name)).unwrap().as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect() };
    let audio = floats("audio.f32");
    let scores = Detector::open(&dir.join("model.onnx")).unwrap().scores(&audio).unwrap();
    let expected = floats("scores.f32");
    assert_eq!(scores.len(), expected.len());
    let worst = scores.iter().zip(&expected).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    println!("{} scores, worst difference {worst:e}", scores.len());
    assert!(worst < 1e-4);

    let reference: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("ref.json")).unwrap()).unwrap();
    let numbers = |name: &str| -> Vec<f64> { reference[name].as_array().unwrap().iter().filter_map(serde_json::Value::as_f64).collect() };
    let word = toml::from_str(&fs::read_to_string(dir.join("word.toml")).unwrap()).unwrap();
    let mut verifier = Verifier::open(&word).unwrap().expect("a language with a second look");
    let mut worst: f64 = 0.0;
    for (time, expected) in numbers("events").into_iter().zip(numbers("margins")) {
        // The end is rounded down there, sometimes to the sample before.
        let hit = ((time + TAIL as f64 / 16000.0) * 16000.0) as usize - TAIL;
        let margin = f64::from(verifier.margin(&audio, hit).unwrap());
        println!("{time:6.2} s: margin {margin:.4}, expected {expected:.4}, piece {}", hit.div_ceil(CHUNK));
        worst = worst.max((margin - expected).abs());
    }
    assert!(worst < 0.05, "{worst}");
}
