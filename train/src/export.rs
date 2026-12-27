//! Writes the trained detector as an ONNX model that hears 80 ms at a time and hands on its state.
use crate::phrase::Tensors;

/// The model without weights, exported once by `export_streaming` of livekit-wakeword (Apache 2.0).
/// The weights have the names of `Net`. Matrices are transposed.
const MODEL: &[u8] = include_bytes!("detector.onnx");
/// Spreads the scores, so that thresholds other than the calibrated one make sense too.
const TEMPERATURE: f32 = 2.0;

fn varint(mut value: u64, out: &mut Vec<u8>) {
    while value > 0x7f {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// A field of a protobuf message that has a length: text, bytes or another message.
fn field(number: u64, content: &[u8], out: &mut Vec<u8>) {
    varint(number << 3 | 2, out);
    varint(content.len() as u64, out);
    out.extend_from_slice(content);
}

/// The message `TensorProto` of ONNX.
fn tensor(name: &str, shape: &[usize], values: impl Iterator<Item = f32>) -> Vec<u8> {
    const FLOAT: u8 = 1;
    let mut out = Vec::new();
    for size in shape {
        varint(1 << 3, &mut out);
        varint(*size as u64, &mut out);
    }
    out.extend([2 << 3, FLOAT]);
    field(8, name.as_bytes(), &mut out);
    field(9, &values.flat_map(f32::to_le_bytes).collect::<Vec<_>>(), &mut out);
    out
}

/// `zero` is the output of the network that becomes the score 0.5.
pub fn onnx(weights: &Tensors, zero: f32) -> Vec<u8> {
    let mut graph = Vec::new();
    for (name, (shape, values)) in weights {
        let values = values.iter().map(|v| match name.as_str() {
            "head.out.weight" => v / TEMPERATURE,
            "head.out.bias" => (v - zero) / TEMPERATURE,
            _ => *v,
        });
        let message = match shape[..] {
            [rows, columns] if name.ends_with("weight") && !name.starts_with("head.conv") => {
                let values: Vec<f32> = values.collect();
                let turned = (0..columns).flat_map(|c| (0..rows).map(move |r| (r, c))).map(|(r, c)| values[r * columns + c]);
                tensor(name, &[columns, rows], turned)
            }
            _ => tensor(name, shape, values),
        };
        field(5, &message, &mut graph);
    }
    // A message that is written twice counts as one with the content of both.
    let mut model = MODEL.to_vec();
    field(7, &graph, &mut model);
    model
}
