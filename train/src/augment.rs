//! Makes clean speech sound as in real rooms and with real microphones. After `augment.py` of
//! livekit-wakeword with the settings of its `robust_aug` and other talkers in 30 % of the clips.
//! `Recipe` holds everything that is random, so that the arithmetic can be compared.
use crate::sound::{Pool, SECOND, peak, power};
use rand::{RngExt, rngs::StdRng};
use rand_distr::{Distribution, Normal, StandardNormal};
use realfft::{RealFftPlanner, num_complex::Complex};
use std::{f32::consts::PI, ops::Range, sync::Mutex};

/// Samples of the longest echo.
const ROOM: usize = SECOND;

static PLANS: Mutex<Option<RealFftPlanner<f32>>> = Mutex::new(None);

/// Changes the spectrum of the sound. `length` is that of the transform.
fn filter(sound: &[f32], length: usize, change: impl FnOnce(&mut [Complex<f32>])) -> Vec<f32> {
    let (forward, back) = {
        let mut plans = PLANS.lock().expect("no panic while planning");
        let plans = plans.get_or_insert_with(RealFftPlanner::new);
        (plans.plan_fft_forward(length), plans.plan_fft_inverse(length))
    };
    let mut wave = sound.to_vec();
    wave.resize(length, 0.0);
    let mut spectrum = forward.make_output_vec();
    forward.process(&mut wave, &mut spectrum).expect("lengths fit");
    change(&mut spectrum);
    // Both are real numbers for a real signal.
    spectrum[0].im = 0.0;
    if length.is_multiple_of(2) {
        spectrum[length / 2].im = 0.0;
    }
    back.process(&mut spectrum, &mut wave).expect("lengths fit");
    wave.truncate(sound.len());
    wave.iter_mut().for_each(|s| *s /= length as f32);
    wave
}

fn spectrum(sound: &[f32], length: usize) -> Vec<Complex<f32>> {
    let mut found = Vec::new();
    filter(sound, length, |s| found = s.to_vec());
    found
}

/// Mean power of the louder half of the frames, so that silence around speech does not count.
fn active_power(sound: &[f32]) -> f32 {
    let mut frames: Vec<f32> = sound.as_chunks::<400>().0.iter().map(|f| power(f)).collect();
    let half = (frames.len() / 2).max(1);
    frames.sort_unstable_by(|a, b| b.total_cmp(a));
    frames[..half].iter().sum::<f32>() / half as f32 + 1e-10
}

pub fn echo(sound: &[f32], room: &[f32]) -> Vec<f32> {
    let length = (sound.len() + room.len()).next_power_of_two();
    let answer = spectrum(room, length);
    let mut wet = filter(sound, length, |s| s.iter_mut().zip(&answer).for_each(|(s, a)| *s *= a));
    let gain = (active_power(sound) / active_power(&wet)).sqrt();
    wet.iter_mut().for_each(|s| *s *= gain);
    wet
}

/// Louder or quieter by up to 6 dB, changing smoothly from one end of the spectrum to the other.
fn equalizer(decibels: &[f32; 8], part: f32) -> f32 {
    let at = part * (decibels.len() - 1) as f32;
    let knot = (at as usize).min(decibels.len() - 2);
    10f32.powf((decibels[knot] + (decibels[knot + 1] - decibels[knot]) * (at - knot as f32)) / 20.0)
}

/// A small microphone hears little below `corner`.
fn high_pass(corner: f32, hertz: f32) -> f32 {
    let r = (hertz / corner).powi(2);
    r / (1.0 + r * r).sqrt()
}

/// Between 16 and 8 kHz, with the filter of torchaudio.
fn change_rate(sound: &[f32], down: usize, up: usize) -> Vec<f32> {
    const ZEROS: f32 = 6.0;
    let base = down.min(up) as f32 * 0.99;
    let width = (ZEROS * down as f32 / base).ceil() as isize;
    let filters: Vec<Vec<f32>> = (0..up)
        .map(|phase| {
            let weight = |i: isize| {
                let t = ((i as f32 / down as f32 - phase as f32 / up as f32) * base).clamp(-ZEROS, ZEROS);
                let window = (t * PI / ZEROS / 2.0).cos().powi(2);
                let sinc = if t == 0.0 { 1.0 } else { (t * PI).sin() / (t * PI) };
                sinc * window * base / down as f32
            };
            (-width..width + down as isize).map(weight).collect()
        })
        .collect();
    let mut padded = vec![0.0; width as usize];
    padded.extend_from_slice(sound);
    padded.resize(padded.len() + width as usize + down, 0.0);
    let length = (sound.len() * up).div_ceil(down);
    let sample = |i: usize| filters[i % up].iter().zip(&padded[i / up * down..]).map(|(f, s)| f * s).sum();
    (0..length).map(sample).collect()
}

/// 8 bits at 8 kHz.
fn telephone(sound: &[f32]) -> Vec<f32> {
    const MU: f32 = 255.0;
    let mut low = change_rate(sound, 2, 1);
    for s in &mut low {
        let q = s.signum() * (MU * s.abs().min(1.0)).ln_1p() / MU.ln_1p();
        let q = ((q + 1.0) / 2.0 * MU).round_ties_even() / MU * 2.0 - 1.0;
        *s = q.signum() * ((1.0 + MU).powf(q.abs()) - 1.0) / MU;
    }
    let mut wide = change_rate(&low, 1, 2);
    wide.truncate(sound.len());
    wide
}

/// What a strong compression leaves: `band` of the spectrum, in steps of `step` decibels, without
/// what is `depth` decibels below the loudest.
#[derive(Clone, Debug)]
pub struct Compression {
    pub band: f32,
    pub step: f32,
    pub depth: f32,
}

fn compress(sound: &[f32], how: &Compression) -> Vec<f32> {
    const SIZE: usize = 512;
    const HOP: usize = 128;
    let window: Vec<f32> = (0..SIZE).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / SIZE as f32).cos()).collect();
    let mirrored = |i: isize| {
        let last = sound.len() as isize - 1;
        let i = i.abs();
        sound[(if i > last { 2 * last - i } else { i }) as usize]
    };
    let starts = || (0..=sound.len() / HOP).map(|t| (t * HOP) as isize - (SIZE / 2) as isize);
    let frame = |start: isize| spectrum(&window.iter().zip(start..).map(|(w, i)| w * mirrored(i)).collect::<Vec<_>>(), SIZE);
    let mut frames: Vec<_> = starts().map(frame).collect();
    let level = |s: &Complex<f32>| ((20.0 * (s.norm() + 1e-7).log10()) / how.step).round_ties_even() * how.step;
    let floor = frames.iter().flatten().map(level).fold(f32::MIN, f32::max) - how.depth;
    let cutoff = how.band * (SIZE / 2 + 1) as f32;
    for (i, s) in frames.iter_mut().flat_map(|f| f.iter_mut().enumerate()) {
        let level = level(s);
        let phase = if s.norm() > 0.0 { *s / s.norm() } else { Complex::new(1.0, 0.0) };
        *s = if (i as f32) < cutoff && level > floor { phase * 10f32.powf(level / 20.0) } else { Complex::default() };
    }
    let (mut out, mut weight) = (vec![0.0; sound.len()], vec![0.0; sound.len()]);
    for (start, spectrum) in starts().zip(&frames) {
        let wave = filter(&[0.0; SIZE], SIZE, |s| s.copy_from_slice(spectrum));
        for ((i, s), w) in (start..).zip(wave).zip(&window) {
            if let Some(o) = usize::try_from(i).ok().and_then(|i| out.get_mut(i)) {
                *o += s * w;
                weight[i as usize] += w * w;
            }
        }
    }
    out.iter_mut().zip(weight).for_each(|(o, w)| *o /= w);
    out
}

#[derive(Clone, Debug)]
pub enum Codec {
    Telephone,
    Compressed(Compression),
}

/// Another sound and how many decibels it is below the speech.
#[derive(Clone, Debug)]
pub struct Other {
    pub sound: Vec<f32>,
    pub below: f32,
}

/// What happens to one clip.
#[derive(Clone, Debug, Default)]
pub struct Recipe {
    /// The clip is replaced by the noise.
    pub only_noise: bool,
    pub room: Option<usize>,
    pub noise: Option<Other>,
    pub talkers: Vec<Other>,
    pub equalizer: Option<[f32; 8]>,
    pub band: Option<Range<f32>>,
    pub high_pass: Option<f32>,
    /// Loudest sample, in decibels of the largest possible one.
    pub level: f32,
    /// Noise of the microphone itself.
    pub hiss: Vec<f32>,
    pub overdrive: Option<f32>,
    pub codec: Option<Codec>,
}

/// What clips are mixed with.
pub struct Surroundings {
    pub rooms: Vec<Vec<f32>>,
    pub noise: Pool<i16>,
    pub speech: Pool<i16>,
}

const TALKER_RMS: f32 = 0.1;

fn equally_loud(sound: &[i16]) -> Vec<f32> {
    let mut sound = crate::sound::to_f32(sound);
    let rms = power(&sound).sqrt() + 1e-6;
    sound.iter_mut().for_each(|s| *s *= TALKER_RMS / rms);
    sound
}

impl Recipe {
    pub fn new(rng: &mut StdRng, around: &Surroundings, length: usize, only_noise: bool) -> Self {
        let noise = (rng.random_bool(0.85) || only_noise).then(|| {
            let babble = rng.random_bool(0.15);
            let sound = if babble { equally_loud(around.speech.piece(rng, length)) } else { crate::sound::to_f32(around.noise.piece(rng, length)) };
            Other { sound, below: rng.random_range(-5.0..25.0) }
        });
        let talkers = if !only_noise && rng.random_bool(0.3) { rng.random_range(2..=4) } else { 0 };
        let mut talker = || Other { sound: equally_loud(around.speech.piece(rng, length)), below: rng.random_range(5.0..15.0) };
        let talkers = (0..talkers).map(|_| talker()).collect();
        let hiss = if rng.random_bool(0.9) {
            let rms = 10f32.powf(rng.random_range(-95.0..-70.0) / 20.0);
            (0..length).map(|_| rms * Distribution::<f32>::sample(&StandardNormal, rng)).collect()
        } else {
            Vec::new()
        };
        Self {
            only_noise,
            room: rng.random_bool(0.5).then(|| rng.random_range(0..around.rooms.len())),
            noise,
            talkers,
            equalizer: rng.random_bool(0.3).then(|| std::array::from_fn(|_| rng.random_range(-6.0..6.0))),
            band: rng.random_bool(0.35).then(|| rng.random_range(50.0..300.0)..rng.random_range(2000.0..7600.0)),
            high_pass: rng.random_bool(0.5).then(|| 80.0 * 5f32.powf(rng.random())),
            level: if rng.random_bool(0.25) { rng.random_range(-65.0..-40.0) } else { rng.random_range(-40.0..-2.0) },
            hiss,
            overdrive: rng.random_bool(0.05).then(|| rng.random_range(1.0..5.0)),
            codec: rng.random_bool(0.25).then(|| {
                if rng.random_bool(0.3) {
                    return Codec::Telephone;
                }
                let (band, step, depth) = (rng.random_range(0.45..0.95), rng.random_range(1.5..5.5), rng.random_range(35.0..60.0));
                Codec::Compressed(Compression { band, step, depth })
            }),
        }
    }

    pub fn apply(&self, mut sound: Vec<f32>, rooms: &[Vec<f32>]) -> Vec<f32> {
        if let Some(room) = self.room {
            sound = echo(&sound, &rooms[room]);
        }
        let speech = active_power(&sound);
        let mut add = |other: &Other, power: f32| {
            let gain = (speech / (power * 10f32.powf(other.below / 10.0))).sqrt();
            sound.iter_mut().zip(&other.sound).for_each(|(s, o)| *s += gain * o);
        };
        if let Some(noise) = &self.noise {
            add(noise, power(&noise.sound) + 1e-10);
        }
        self.talkers.iter().for_each(|t| add(t, TALKER_RMS * TALKER_RMS));
        if let Some(noise) = self.noise.as_ref().filter(|_| self.only_noise) {
            sound.copy_from_slice(&noise.sound);
        }
        if self.equalizer.is_some() || self.band.is_some() || self.high_pass.is_some() {
            let step = SECOND as f32 / sound.len() as f32;
            sound = filter(&sound, sound.len(), |spectrum| {
                let last = (spectrum.len() - 1) as f32;
                for (i, s) in spectrum.iter_mut().enumerate() {
                    let hertz = i as f32 * step;
                    let mut gain = self.high_pass.map_or(1.0, |corner| high_pass(corner, hertz));
                    if self.band.as_ref().is_some_and(|b| hertz < b.start || hertz > b.end) {
                        gain = 0.0;
                    } else if let Some(decibels) = &self.equalizer {
                        gain *= equalizer(decibels, i as f32 / last);
                    }
                    *s *= gain;
                }
            });
        }
        let gain = 10f32.powf(self.level / 20.0) / (peak(&sound) + 1e-6);
        sound.iter_mut().for_each(|s| *s *= gain);
        sound.iter_mut().zip(&self.hiss).for_each(|(s, h)| *s += h);
        if let Some(drive) = self.overdrive {
            sound.iter_mut().for_each(|s| *s = (*s * drive * 3.0).tanh() / 3.0);
        }
        match &self.codec {
            Some(Codec::Telephone) => sound = telephone(&sound),
            Some(Codec::Compressed(how)) => sound = compress(&sound, how),
            None => {}
        }
        sound.iter_mut().for_each(|s| *s = (s.clamp(-1.0, 1.0) * 32767.0).round_ties_even() / 32767.0);
        sound
    }
}

/// How a made-up room answers a click: the direct sound, a few early reflections, and an echo that
/// fades. Reverberation and distance are spread like those of the MIT survey of everyday rooms.
pub fn room(rng: &mut StdRng) -> Vec<f32> {
    let normal = |rng: &mut StdRng, mean, deviation| Normal::new(mean, deviation).expect("a valid deviation").sample(rng);
    let fade: f32 = normal(rng, -1.4f32, 0.8).exp().clamp(0.05, 1.2);
    let direct_to_echo = normal(rng, 8.0f32, 5.0).clamp(-3.0, 20.0);
    let gap = rng.random_range(0.001..0.006) * SECOND as f32;
    // Walls take more of the high tones with each reflection.
    let dullness: f32 = rng.random_range(0.2..0.7);
    let mut before = 0.0;
    let mut answer: Vec<f32> = (0..ROOM)
        .map(|i| {
            let t = i as f32;
            if t < gap {
                return 0.0;
            }
            // Reflections come one by one at first.
            let dense = ((t - gap) / (0.03 * SECOND as f32)).min(1.0);
            let click: f32 = if rng.random_bool(f64::from(0.02 + 0.98 * dense * dense)) { StandardNormal.sample(rng) } else { 0.0 };
            let click = click * 10f32.powf(-3.0 * t / SECOND as f32 / fade) / (0.02 + 0.98 * dense * dense).sqrt();
            before = dullness * before + (1.0 - dullness) * click;
            before
        })
        .collect();
    let echo: f32 = answer.iter().map(|s| s * s).sum::<f32>() + 1e-12;
    let gain = (10f32.powf(-direct_to_echo / 10.0) / echo).sqrt();
    answer.iter_mut().for_each(|s| *s *= gain);
    // No loudspeaker and no microphone gives a perfect click.
    for (at, height) in [(0, 0.85), (1, 0.5), (2, 0.15)] {
        answer[at] += height;
    }
    let norm = answer.iter().map(|s| s * s).sum::<f32>().sqrt();
    answer.iter_mut().for_each(|s| *s /= norm);
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn tone(hertz: f32) -> Vec<f32> {
        (0..40960).map(|i| 0.3 * (2.0 * PI * hertz * i as f32 / SECOND as f32).sin()).collect()
    }

    #[test]
    fn noise_and_talkers_have_the_loudness_of_the_recipe() {
        let clean = Recipe { level: -10.0, ..Recipe::default() };
        let loud = clean.apply(tone(500.0), &[]);
        assert!((peak(&loud) - 10f32.powf(-0.5)).abs() < 1e-3);

        let noise = Other { sound: tone(3000.0), below: 10.0 };
        let mixed = Recipe { noise: Some(noise), ..clean }.apply(tone(500.0), &[]);
        // Bins of 0.39 Hz.
        let spectrum = spectrum(&mixed, mixed.len());
        let part = |range: Range<usize>| spectrum[range].iter().map(Complex::norm_sqr).sum::<f32>();
        assert!((10.0 * (part(0..2560) / part(5120..20480)).log10() - 10.0).abs() < 0.2);
    }

    #[test]
    fn recipes_keep_length_and_stay_in_range() {
        let mut rng = StdRng::seed_from_u64(1);
        let noise = |rng: &mut StdRng| (0..90_000).map(|_| rng.random_range(-9000..9000)).collect();
        let around = Surroundings { rooms: (0..4).map(|_| room(&mut rng)).collect(), noise: Pool(noise(&mut rng)), speech: Pool(noise(&mut rng)) };
        for i in 0..200 {
            let recipe = Recipe::new(&mut rng, &around, 40960, i % 5 == 0);
            let sound = recipe.apply(if i % 5 == 0 { vec![0.0; 40960] } else { tone(700.0) }, &around.rooms);
            assert_eq!(sound.len(), 40960);
            assert!(sound.iter().all(|s| s.is_finite() && s.abs() <= 1.0) && peak(&sound) > 0.0, "{i}");
        }
    }
}
