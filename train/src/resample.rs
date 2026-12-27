//! Changes the sample rate of recordings.
use std::f64::consts::PI;

/// Zero crossings of the filter on each side, and its Kaiser window: flat to
/// 91% of the lower Nyquist frequency, 120 dB down at 100%, as soxr's HQ.
const HALF: f64 = 92.0;
const BETA: f64 = 12.3;
const CUTOFF: f64 = 0.956;

fn bessel(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > sum * 1e-17 {
        term *= (x / (2.0 * k)).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

/// Changes the sample rate of mono audio.
pub fn resample(audio: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || audio.is_empty() {
        return audio.to_vec();
    }
    let gcd = {
        let (mut a, mut b) = (from, to);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let (up, down) = ((to / gcd) as usize, (from / gcd) as usize);
    let scale = CUTOFF * (f64::from(to) / f64::from(from)).min(1.0);
    let half = (HALF / scale).ceil() as usize;
    let norm = bessel(BETA);
    // One filter per output phase, over input samples -half + 1 ..= half.
    let taps = 2 * half;
    let mut filters = Vec::with_capacity(up * taps);
    for phase in 0..up {
        for k in 0..taps {
            let t = k as f64 - (half - 1) as f64 - phase as f64 / up as f64;
            let x = t / half as f64;
            let window = if x.abs() < 1.0 { bessel(BETA * (1.0 - x * x).sqrt()) / norm } else { 0.0 };
            let sinc = if t == 0.0 { 1.0 } else { (PI * t * scale).sin() / (PI * t * scale) };
            filters.push((scale * sinc * window) as f32);
        }
    }
    (0..(audio.len() * up).div_ceil(down))
        .map(|n| {
            let (at, phase) = (n * down / up, n * down % up);
            let filter = &filters[phase * taps..][..taps];
            let skip = (half - 1).saturating_sub(at);
            let start = (at + skip + 1) - half;
            let end = (at + half + 1).min(audio.len());
            audio[start..end].iter().zip(&filter[skip..]).map(|(a, f)| a * f).sum()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::resample;
    use std::f64::consts::TAU;

    #[test]
    fn keeps_a_tone_and_its_phase() {
        let tone = |rate: u32, n: usize| -> Vec<f32> { (0..n).map(|i| (i as f64 * 1000.0 * TAU / f64::from(rate)).sin() as f32).collect() };
        for (from, to) in [(16_000, 24_000), (24_000, 16_000), (44_100, 24_000)] {
            let out = resample(&tone(from, from as usize / 2), from, to);
            assert_eq!(out.len(), to as usize / 2);
            let inner = 1000..out.len() - 1000;
            for (a, b) in out[inner.clone()].iter().zip(&tone(to, out.len())[inner]) {
                assert!((a - b).abs() < 1e-3, "{from} -> {to}: {a} {b}");
            }
        }
    }

    #[test]
    fn removes_what_the_lower_rate_cannot_hold() {
        let high: Vec<f32> = (0..24_000).map(|i| (i as f64 * 9000.0 * TAU / 24_000.0).sin() as f32).collect();
        let out = resample(&high, 24_000, 16_000);
        assert!(out[1000..15_000].iter().all(|v| v.abs() < 1e-4));
    }
}
