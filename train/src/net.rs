//! The detector of livekit-wakeword v2 (Apache 2.0), with the tensor names of its PyTorch weights.
use crate::phrase::Tensors;
use burn::tensor::{Bool, Device, Distribution, Int, Tensor, TensorData, activation::*, module::*, ops::ConvOptions};
use std::collections::BTreeMap;

const HEADS: usize = 4;
/// Frames before the current one that attention sees.
const LEFT: i64 = 32;
/// Frames that the head sees.
pub const CONTEXT: usize = 16;
/// Samples per frame.
pub const FRAME: usize = 1280;
/// Part of the values that a training step leaves out.
const DROPOUT: f64 = 0.1;

/// Parameters are flat, so that optimizer and average treat all of them alike.
pub struct Net {
    pub weights: BTreeMap<String, (Tensor<1>, Vec<usize>)>,
    pub training: bool,
}

impl Net {
    fn get<const D: usize>(&self, name: &str) -> Tensor<D> {
        let (flat, shape) = self.weights.get(name).unwrap_or_else(|| panic!("no tensor {name}"));
        flat.clone().reshape(<[usize; D]>::try_from(shape.as_slice()).unwrap())
    }
    fn flat(&self, name: &str) -> Tensor<1> {
        self.weights[name].0.clone()
    }
    fn linear<const D: usize>(&self, name: &str, x: Tensor<D>) -> Tensor<D> {
        linear(x, self.get::<2>(&format!("{name}.weight")).swap_dims(0, 1), Some(self.flat(&format!("{name}.bias"))))
    }
    fn norm<const D: usize>(&self, name: &str, x: Tensor<D>) -> Tensor<D> {
        layer_norm(x, self.flat(&format!("{name}.weight")), Some(self.flat(&format!("{name}.bias"))), 1e-5)
    }
    fn conv2(&self, name: &str, x: Tensor<4>, stride: usize, padding: [(usize, usize); 2], groups: usize) -> Tensor<4> {
        let options = ConvOptions { stride: [stride; 2], padding, dilation: [1; 2], groups };
        conv2d(x, self.get(&format!("{name}.weight")), Some(self.flat(&format!("{name}.bias"))), options)
    }
    fn conv1(&self, name: &str, x: Tensor<3>, padding: (usize, usize), groups: usize) -> Tensor<3> {
        let options = ConvOptions { stride: [1], padding: [padding], dilation: [1], groups };
        conv1d(x, self.get(&format!("{name}.weight")), Some(self.flat(&format!("{name}.bias"))), options)
    }

    fn dropout<const D: usize>(&self, x: Tensor<D>) -> Tensor<D> {
        if !self.training {
            return x;
        }
        let kept = x.clone().inner().random_like(Distribution::Bernoulli(1.0 - DROPOUT)) / (1.0 - DROPOUT);
        x * kept.autodiff()
    }

    /// Log-mel spectrum, 10 ms per frame.
    pub fn mel(&self, wav: Tensor<2>) -> Tensor<3> {
        let [b, n] = wav.dims();
        // The spectrum as a matrix product. The same as a convolution with 512 taps, and far faster on Vulkan.
        let padded = Tensor::cat(vec![Tensor::zeros([b, 352], &wav.device()), wav], 1);
        let t = (n + 352 - 512) / 160 + 1;
        let windows: Tensor<3> = padded.unfold(1, 512, 160);
        let basis = self.get::<3>("encoder.frontend.basis").reshape([514, 512]).swap_dims(0, 1);
        let s = windows.reshape([b * t, 512]).matmul(basis).powi_scalar(2);
        let power = s.clone().slice([0..b * t, 0..257]) + s.slice([0..b * t, 257..514]);
        let mel = power.matmul(self.get::<2>("encoder.frontend.fb")).reshape([b, t, 40]);
        let p = |n: &str| self.flat(&format!("encoder.frontend.mel_{n}")).reshape([1, 1, 1]);
        ((mel + p("floor")).log() + p("offset")) / p("scale")
    }

    fn feed_forward(&self, name: &str, x: Tensor<3>) -> Tensor<3> {
        let x = silu(self.linear(&format!("{name}.1"), self.norm(&format!("{name}.0"), x)));
        self.dropout(self.linear(&format!("{name}.4"), self.dropout(x)))
    }

    fn attention(&self, name: &str, x: Tensor<3>, rope: &(Tensor<4>, Tensor<4>), hidden: &Tensor<4, Bool>) -> Tensor<3> {
        let [b, t, d] = x.dims();
        let dh = d / HEADS;
        let qkv = self.linear(&format!("{name}.qkv"), x).reshape([b, t, 3, HEADS, dh]).permute([2, 0, 3, 1, 4]);
        let part = |i: usize| qkv.clone().slice([i..i + 1, 0..b, 0..HEADS, 0..t, 0..dh]).reshape([b, HEADS, t, dh]);
        let turn = |x: Tensor<4>| {
            let pairs = x.reshape([b * HEADS, t, dh / 2, 2]);
            let one = pairs.clone().slice([0..b * HEADS, 0..t, 0..dh / 2, 0..1]);
            let two = pairs.slice([0..b * HEADS, 0..t, 0..dh / 2, 1..2]);
            let (cos, sin) = (rope.0.clone(), rope.1.clone());
            let out = Tensor::cat(vec![one.clone() * cos.clone() - two.clone() * sin.clone(), one * sin + two * cos], 3);
            out.reshape([b, HEADS, t, dh])
        };
        let (q, k, v) = (turn(part(0)), turn(part(1)), part(2));
        let scores = q.matmul(k.swap_dims(2, 3)) / (dh as f64).sqrt();
        let y = softmax(scores.mask_fill(hidden.clone(), f32::NEG_INFINITY), 3).matmul(v);
        self.linear(&format!("{name}.o"), y.swap_dims(1, 2).reshape([b, t, d]))
    }

    fn subsample(&self, x: Tensor<4>) -> Tensor<4> {
        let causal = [(1, 1), (1, 0)];
        let x = relu(self.conv2("encoder.sub.0", x, 2, causal, 1));
        let x = relu(self.conv2("encoder.sub.3", self.conv2("encoder.sub.2", x, 2, causal, 64), 1, [(0, 0); 2], 1));
        relu(self.conv2("encoder.sub.6", self.conv2("encoder.sub.5", x, 2, causal, 64), 1, [(0, 0); 2], 1))
    }

    pub fn encoder(&self, wav: Tensor<2>) -> Tensor<3> {
        let device = wav.device();
        let mel = self.mel(wav);
        let [b, t, f] = mel.dims();
        let x = self.subsample(mel.swap_dims(1, 2).reshape([b, 1, f, t]));
        let [_, c, fq, t] = x.dims();
        let mut x = self.linear("encoder.lin", x.permute([0, 3, 1, 2]).reshape([b, t, c * fq]));
        let dh = x.dims()[2] / HEADS;
        let angles: Vec<f32> = (0..t).flat_map(|p| (0..dh / 2).map(move |i| p as f32 / 10000f32.powf(2.0 * i as f32 / dh as f32))).collect();
        let table = |f: fn(f32) -> f32| Tensor::<4>::from_data(TensorData::new(angles.iter().map(|a| f(*a)).collect::<Vec<_>>(), [1, t, dh / 2, 1]), &device);
        let rope = (table(f32::cos), table(f32::sin));
        let hidden: Vec<i64> = (0..t as i64).flat_map(|q| (0..t as i64).map(move |k| i64::from(k > q || q - k > LEFT))).collect();
        let hidden = Tensor::<4, Int>::from_data(TensorData::new(hidden, [1, 1, t, t]), &device).equal_elem(1);
        for i in 0..4 {
            let part = |s: &str| format!("encoder.blocks.{i}.{s}");
            x = x.clone() + self.feed_forward(&part("ff1"), x) * 0.5;
            let y = self.attention(&format!("encoder.blocks.{i}"), self.norm(&part("ln_att"), x.clone()), &rope, &hidden);
            x = x + self.dropout(y);
            let y = glu(self.linear(&part("pw1"), self.norm(&part("ln_conv"), x.clone())), 2).swap_dims(1, 2);
            let y = self.conv1(&part("dw"), y, (14, 0), 144).swap_dims(1, 2);
            x = x + self.dropout(self.linear(&part("pw2"), silu(self.norm(&part("conv_norm"), y))));
            x = x.clone() + self.feed_forward(&part("ff2"), x) * 0.5;
            x = self.norm(&part("ln_out"), x);
        }
        self.linear("encoder.out", x)
    }

    /// Logits of the last `last` positions.
    pub fn logits(&self, frames: Tensor<3>, last: usize) -> Tensor<2> {
        let frames = self.norm("norm", frames);
        let [b, t, d] = frames.dims();
        let from = t - (last + CONTEXT - 1);
        let windows = (0..last).map(|i| frames.clone().slice([0..b, from + i..from + i + CONTEXT, 0..d]).reshape([b, 1, CONTEXT, d])).collect();
        let mut x = Tensor::cat(windows, 1).reshape([b * last, CONTEXT, d]).swap_dims(1, 2);
        for i in [0, 3, 6] {
            x = self.conv1(&format!("head.conv.{i}"), x, (1, 1), 1);
            let [n, c, w] = x.dims();
            x = relu(self.norm(&format!("head.conv.{}", i + 1), x.reshape([n, c * w])).reshape([n, c, w]));
        }
        let x = x.swap_dims(1, 2);
        let [n, w, c] = x.dims();
        let dh = c / HEADS;
        let qkv = linear(x.clone(), self.get::<2>("head.attention.in_proj_weight").swap_dims(0, 1), Some(self.flat("head.attention.in_proj_bias")));
        let part = |i: usize| qkv.clone().slice([0..n, 0..w, i * c..(i + 1) * c]).reshape([n, w, HEADS, dh]).swap_dims(1, 2);
        let scores = part(0).matmul(part(1).swap_dims(2, 3)) / (dh as f64).sqrt();
        let y = softmax(scores, 3).matmul(part(2)).swap_dims(1, 2).reshape([n, w, c]);
        let x = self.norm("head.attn_norm", x + self.linear("head.attention.out_proj", y)).mean_dim(1).reshape([n, c]);
        self.linear("head.out", x).reshape([b, last])
    }

    pub fn new(weights: &Tensors, device: &Device) -> Self {
        let load = |(name, (shape, values)): (&String, &(Vec<usize>, Vec<f32>))| {
            (name.clone(), (Tensor::from_data(TensorData::new(values.clone(), [values.len()]), device), shape.clone()))
        };
        Self { weights: weights.iter().map(load).collect(), training: false }
    }
}
