//! Turns the detector of livekit-wakeword, which knows no phrase, into a first detector of one:
//! a small network reads the spelling and says how to scale and shift the last layers.
use safetensors::{Dtype, SafeTensors, tensor::TensorView};
use std::{collections::BTreeMap, fs::File, io::Read, path::Path};
use unicode_normalization::UnicodeNormalization;

/// Shape and values by name.
pub type Tensors = BTreeMap<String, (Vec<usize>, Vec<f32>)>;

pub fn read(bytes: &[u8]) -> Result<Tensors, String> {
    let file = SafeTensors::deserialize(bytes).map_err(|e| e.to_string())?;
    let floats = file.tensors().into_iter().filter(|(_, t)| t.dtype() == Dtype::F32);
    let values = |t: &TensorView| t.data().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    Ok(floats.map(|(name, t)| (name, (t.shape().to_vec(), values(&t)))).collect())
}

pub fn write(tensors: &Tensors) -> Result<Vec<u8>, String> {
    let bytes: Vec<(&String, &Vec<usize>, Vec<u8>)> =
        tensors.iter().map(|(name, (shape, values))| (name, shape, values.iter().flat_map(|v| v.to_le_bytes()).collect())).collect();
    let views = bytes.iter().map(|(name, shape, data)| Ok((*name, TensorView::new(Dtype::F32, (*shape).clone(), data)?)));
    let views = views.collect::<Result<Vec<_>, safetensors::SafeTensorError>>().map_err(|e| e.to_string())?;
    safetensors::serialize(views, None).map_err(|e| e.to_string())
}

/// `y = weight * x + bias`
fn linear(tensors: &Tensors, weight: &str, bias: &str, x: &[f32]) -> Vec<f32> {
    let rows = tensors[weight].1.chunks_exact(x.len());
    rows.zip(&tensors[bias].1).map(|(row, b)| row.iter().zip(x).map(|(w, x)| w * x).sum::<f32>() + b).collect()
}

/// One direction of one layer of a GRU, as PyTorch computes it.
fn recur<'a>(tensors: &Tensors, layer: &str, inputs: impl Iterator<Item = &'a Vec<f32>>) -> Vec<Vec<f32>> {
    let name = |kind: &str| format!("phrase.rnn.{kind}_{layer}");
    let size = tensors[&name("bias_ih")].1.len() / 3;
    let sigmoid = |x: f32| 1.0 / (1.0 + (-x).exp());
    let mut state = vec![0.0; size];
    let step = |input: &'a Vec<f32>| {
        let i = linear(tensors, &name("weight_ih"), &name("bias_ih"), input);
        let h = linear(tensors, &name("weight_hh"), &name("bias_hh"), &state);
        for k in 0..size {
            let reset = sigmoid(i[k] + h[k]);
            let keep = sigmoid(i[size + k] + h[size + k]);
            let new = (i[2 * size + k] + reset * h[2 * size + k]).tanh();
            state[k] = (1.0 - keep) * new + keep * state[k];
        }
        state.clone()
    };
    inputs.map(step).collect()
}

fn encode(tensors: &Tensors, phrase: &str) -> Vec<f32> {
    let (shape, table) = &tensors["phrase.emb.weight"];
    let mut bytes: Vec<u8> = phrase.to_lowercase().nfc().collect::<String>().into_bytes();
    bytes.truncate(96);
    let mut states: Vec<Vec<f32>> = bytes.iter().map(|b| table[(usize::from(*b) + 2) * shape[1]..][..shape[1]].to_vec()).collect();
    for layer in ["l0", "l1"] {
        let forward = recur(tensors, layer, states.iter());
        let mut back = recur(tensors, &format!("{layer}_reverse"), states.iter().rev());
        back.reverse();
        states = forward.into_iter().zip(back).map(|(f, b)| [f, b].concat()).collect();
    }
    let mean = |k| states.iter().map(|s| s[k]).sum::<f32>() / states.len() as f32;
    let last = states.last().expect("a word has letters");
    let mut summary: Vec<f32> = (0..last.len()).map(mean).collect();
    summary.extend_from_slice(last);
    let mut inner = linear(tensors, "phrase.mlp.0.weight", "phrase.mlp.0.bias", &summary);
    inner.iter_mut().for_each(|x| *x /= 1.0 + (-*x).exp());
    linear(tensors, "phrase.mlp.2.weight", "phrase.mlp.2.bias", &inner)
}

/// The layers that depend on the phrase, in the order of the scales and shifts.
fn adapted() -> Vec<String> {
    let block = |i| ["ff1.0", "ln_att", "ln_conv", "conv_norm", "ff2.0", "ln_out"].map(|layer| format!("encoder.blocks.{i}.{layer}"));
    let head = ["norm", "head.conv.1", "head.conv.4", "head.conv.7", "head.attn_norm"].map(String::from);
    [2, 3].into_iter().flat_map(block).chain(head).collect()
}

/// A detector for `phrase`, which has to be in the Latin alphabet: the network knows no other.
pub fn bake(mut tensors: Tensors, phrase: &str) -> Tensors {
    let change = encode(&tensors, phrase);
    let (mut scales, mut shifts) = change.split_at(change.len() / 2);
    for layer in adapted() {
        let mut width = 0;
        for kind in ["weight", "bias"] {
            let (shape, values) = tensors.get_mut(&format!("det.{layer}.{kind}")).expect("the network has this layer");
            width = shape[0];
            let rows = values.chunks_exact_mut(shape[1..].iter().product());
            for (row, (scale, shift)) in rows.zip(scales.iter().zip(shifts)) {
                let shift = if kind == "bias" { *shift } else { 0.0 };
                row.iter_mut().for_each(|v| *v = *v * (1.0 + scale) + shift);
            }
        }
        (scales, shifts) = (&scales[width..], &shifts[width..]);
    }
    tensors.into_iter().filter_map(|(name, tensor)| Some((name.strip_prefix("det.")?.to_owned(), tensor))).collect()
}

/// The network from the archive of LiveKit.
pub fn load(archive: &Path) -> Result<Tensors, String> {
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        if entry.path().is_ok_and(|p| p.ends_with("standard/model.safetensors")) {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            return read(&bytes);
        }
    }
    Err("the archive has no detector".into())
}
