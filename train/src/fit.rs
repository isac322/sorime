//! Teaches the detector on the GPU: AdamW with a warm-up and a cosine schedule on the last layers
//! of the encoder and on the head. The result is the average of the last steps.
use crate::{
    augment::{Recipe, Surroundings},
    batch::{Corpus, SCORED, WINDOW},
    net::Net,
    phrase::Tensors,
    sound::{SECOND, to_f32},
};
use burn_tensor::{Device, Tensor, TensorData, activation::log_sigmoid};
use rand::{SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use sorime_wake::hits;
use std::{f64::consts::PI, fs, ops::Range, path::Path, sync::mpsc, thread};

const WARM_UP: f64 = 500.0;
const HEAD_RATE: f64 = 1e-3;
const ENCODER_RATE: f64 = 1e-4;
const WEIGHT_DECAY: f64 = 0.01;
const BETAS: (f64, f64) = (0.9, 0.999);
/// Longest step in the direction of the gradients.
const LONGEST: f32 = 5.0;
/// The training goes on from here after it was stopped by force.
const SAVE_EVERY: usize = 250;

/// The trained values one after the other, so that the optimizer is a few operations.
pub struct Fit {
    net: Net,
    device: Device,
    trained: Vec<(String, Range<usize>)>,
    values: Tensor<1>,
    momentum: Tensor<1>,
    variance: Tensor<1>,
    average: Tensor<1>,
    /// Learning rate of each value, as a part of that of the head.
    rates: Tensor<1>,
    pub step: usize,
    pub steps: usize,
}

fn is_head(name: &str) -> bool {
    name.starts_with("head.") || name.starts_with("norm.")
}

fn is_trained(name: &str) -> bool {
    is_head(name) || ["encoder.blocks.2.", "encoder.blocks.3.", "encoder.out."].iter().any(|p| name.starts_with(p))
}

fn row(values: Vec<f32>, device: &Device) -> Tensor<1> {
    let length = values.len();
    Tensor::from_data(TensorData::new(values, [length]), device)
}

fn numbers(tensor: Tensor<1>) -> Result<Vec<f32>, String> {
    tensor.into_data().try_to_vec().map_err(|e| format!("{e:?}"))
}

impl Fit {
    pub fn new(weights: &Tensors, steps: usize, device: &Device) -> Self {
        let mut at = 0;
        let mut trained = Vec::new();
        let (mut values, mut rates) = (Vec::new(), Vec::new());
        for (name, (_, v)) in weights.iter().filter(|(name, _)| is_trained(name)) {
            trained.push((name.clone(), at..at + v.len()));
            at += v.len();
            values.extend_from_slice(v);
            rates.resize(at, if is_head(name) { 1.0 } else { (ENCODER_RATE / HEAD_RATE) as f32 });
        }
        let values = row(values, device);
        let zeros = Tensor::zeros([at], device);
        Self {
            net: Net { training: true, ..Net::new(weights, &device.clone().autodiff()) },
            device: device.clone(),
            trained,
            momentum: zeros.clone(),
            variance: zeros,
            average: values.clone(),
            values,
            rates: row(rates, device),
            step: 0,
            steps,
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let state = [&self.values, &self.momentum, &self.variance, &self.average].map(Tensor::clone);
        let mut saved = numbers(Tensor::cat(state.into(), 0))?;
        saved.push(self.step as f32);
        let new = path.with_extension("new");
        let bytes: Vec<u8> = saved.into_iter().flat_map(f32::to_le_bytes).collect();
        fs::write(&new, bytes).and_then(|()| fs::rename(new, path)).map_err(|e| e.to_string())
    }

    /// Goes on from a file of `save`, if it is one of this training.
    pub fn resume(&mut self, path: &Path) {
        let bytes = fs::read(path).unwrap_or_default();
        let saved: Vec<f32> = bytes.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let length = self.values.dims()[0];
        if saved.len() == 4 * length + 1 {
            let part = |i: usize| row(saved[i * length..][..length].to_vec(), &self.device);
            [self.values, self.momentum, self.variance, self.average] = std::array::from_fn(part);
            self.step = saved[4 * length] as usize;
        }
    }

    /// One step with a batch in `parts` pieces, which gives the same as in one piece except for
    /// what is left out at random. Returns the loss.
    pub fn learn(&mut self, sound: &[f32], labels: &[f32], weights: &[f32], parts: usize) -> Result<f32, String> {
        let learning = self.device.clone().autodiff();
        for (name, range) in &self.trained {
            let value = self.values.clone().slice([range.clone()]).autodiff().require_grad();
            self.net.weights.get_mut(name).expect("trained values are in the network").0 = value;
        }
        let rows = labels.len() / SCORED;
        let total: f32 = weights.iter().sum();
        let mut loss = Tensor::<1>::zeros([1], &self.device);
        let mut gradient: Option<Tensor<1>> = None;
        for part in 0..parts {
            let rows = part * rows / parts..(part + 1) * rows / parts;
            let count = rows.len();
            let piece = |all: &[f32], width: usize| {
                Tensor::<2>::from_data(TensorData::new(all[rows.start * width..rows.end * width].to_vec(), [count, width]), &learning)
            };
            let logits = self.net.logits(self.net.encoder(piece(sound, WINDOW)), SCORED);
            let labels = piece(labels, SCORED);
            let entropy = -(log_sigmoid(logits.clone()) * labels.clone() + log_sigmoid(-logits) * (-labels + 1.0));
            let part_loss = (entropy * piece(weights, SCORED)).sum() / total;
            let mut gradients = part_loss.backward();
            let flat = self.trained.iter().map(|(name, _)| self.net.weights[name].0.grad_remove(&mut gradients).expect("every trained value counts"));
            let flat = Tensor::cat(flat.collect(), 0);
            gradient = Some(match gradient {
                Some(sum) => sum + flat,
                None => flat,
            });
            loss = loss + part_loss.inner();
        }
        self.descend(gradient.expect("at least one part"));
        let loss = numbers(loss)?[0];
        if loss.is_finite() { Ok(loss) } else { Err("the training diverged".into()) }
    }

    fn descend(&mut self, gradient: Tensor<1>) {
        let length = gradient.clone().powi_scalar(2).sum().sqrt();
        let gradient = gradient * (length + 1e-6).recip().mul_scalar(LONGEST).clamp_max(1.0);
        let step = self.step as f64;
        let warm = ((step + 1.0) / WARM_UP).min(1.0);
        let rate = HEAD_RATE * warm * 0.5 * (1.0 + (PI * step / self.steps as f64).cos());
        let (b1, b2) = BETAS;
        self.momentum = self.momentum.clone() * b1 + gradient.clone() * (1.0 - b1);
        self.variance = self.variance.clone() * b2 + gradient.powi_scalar(2) * (1.0 - b2);
        let corrected = (1.0 - b1.powf(step + 1.0), 1.0 - b2.powf(step + 1.0));
        let change = self.momentum.clone() / corrected.0 / ((self.variance.clone() / corrected.1).sqrt() + 1e-8);
        let rates = self.rates.clone() * rate;
        self.values = self.values.clone() * (-(rates.clone() * WEIGHT_DECAY) + 1.0) - rates * change;
        let keep = (1.0 + step) / (10.0 + step);
        self.average = self.average.clone() * keep + self.values.clone() * (1.0 - keep);
        self.step += 1;
    }

    /// The averaged network.
    pub fn result(&self, weights: &Tensors) -> Result<Tensors, String> {
        let average = numbers(self.average.clone())?;
        let mut result = weights.clone();
        for (name, range) in &self.trained {
            result.get_mut(name).expect("trained values are in the network").1.copy_from_slice(&average[range.clone()]);
        }
        Ok(result)
    }
}

/// None if `each`, which gets the number of steps done, returned false. The next call with the
/// same arguments goes on from there.
pub fn train(
    weights: &Tensors,
    corpus: &Corpus,
    (steps, parts): (usize, usize),
    device: &Device,
    save: &Path,
    mut each: impl FnMut(usize, f32) -> bool,
) -> Result<Option<Tensors>, String> {
    let mut fit = Fit::new(weights, steps, device);
    fit.resume(save);
    let from = fit.step;
    thread::scope(|scope| {
        let (batches, next) = mpsc::sync_channel(2);
        // Ends when nobody wants the next batch.
        scope.spawn(move || {
            let batch = |step| corpus.batch(step, step as f32 / steps as f32);
            (from..steps).all(|step| batches.send(batch(step)).is_ok())
        });
        for batch in next {
            device.seed(fit.step as u64);
            let loss = fit.learn(&batch.sound, &batch.labels, &batch.weights, parts)?;
            let go_on = each(fit.step, loss);
            if !go_on || fit.step.is_multiple_of(SAVE_EVERY) || fit.step == steps {
                fit.save(save)?;
            }
            if !go_on {
                return Ok(None);
            }
        }
        fit.result(weights).map(Some)
    })
}

/// The output of the network that sound without the word reaches `per_hour` times in an hour,
/// for speech and for noise alone, whichever is higher. Both sound as in the training.
pub fn calibrate(weights: &Tensors, around: &Surroundings, per_hour: f32, device: &Device) -> Result<f32, String> {
    const MINUTES: usize = 120;
    const NOISE_MINUTES: usize = 40;
    /// Minutes at a time.
    const PART: usize = 4;
    let net = Net::new(weights, device);
    let minute = 60 * SECOND;
    let mut zero = f32::MIN;
    for (only_noise, minutes) in [(false, MINUTES), (true, NOISE_MINUTES)] {
        let mut outputs = Vec::new();
        for first in (0..minutes).step_by(PART) {
            let clip = |i: usize| {
                let mut rng = StdRng::seed_from_u64(0xca11 ^ (i as u64) << 1 ^ u64::from(only_noise));
                let sound = if only_noise { vec![0.0; minute] } else { to_f32(around.speech.piece(&mut rng, minute)) };
                Recipe::new(&mut rng, around, minute, only_noise).apply(sound, &around.rooms)
            };
            let count = PART.min(minutes - first);
            let sound: Vec<f32> = (first..first + count).into_par_iter().flat_map_iter(clip).collect();
            let frames = net.encoder(Tensor::from_data(TensorData::new(sound, [count, minute]), device));
            let last = frames.dims()[1] + 1 - crate::net::CONTEXT;
            outputs.extend(numbers(net.logits(frames, last).reshape([count * last]))?);
        }
        zero = zero.max(threshold(&outputs, minutes as f32 / 60.0, per_hour));
    }
    Ok(zero)
}

/// The lowest output, in steps of 0.01, that is reached at most `per_hour` times in an hour.
pub fn threshold(outputs: &[f32], hours: f32, per_hour: f32) -> f32 {
    let mut steps: Vec<i32> = outputs.iter().map(|o| (o * 100.0).round_ties_even() as i32).collect();
    steps.sort_unstable_by(|a, b| b.cmp(a));
    steps.dedup();
    for step in &steps {
        let limit = *step as f32 / 100.0;
        if hits(outputs, limit).len() as f32 / hours > per_hour {
            return limit + 0.01;
        }
    }
    outputs.iter().copied().fold(f32::MAX, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_counts_an_event_once() {
        let mut outputs = vec![-5.0; 45_000];
        // Four events in an hour, each of three frames.
        for (at, height) in [(1000, 4.0), (9000, 3.0), (20_000, 2.0), (30_000, 1.0)] {
            outputs[at..at + 3].fill(height);
        }
        assert!((threshold(&outputs, 1.0, 2.0) - 2.01).abs() < 1e-4);
        assert!((threshold(&outputs, 1.0, 0.5) - 4.01).abs() < 1e-4);
    }
}
