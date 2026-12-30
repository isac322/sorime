//! The trained model of a wake word. It hears the sound in pieces and remembers what it needs.
use ort::{
    session::{Session, SessionInputValue},
    value::{DynValue, Outlet, Tensor, TensorElementType, TensorRef, ValueType},
};
use std::{mem, path::Path};

/// Samples that the model hears at a time.
pub const CHUNK: usize = 1280;
/// Pieces of silence before the first sound, as in the training.
const WARM_UP: usize = 25;

pub struct Detector {
    session: Session,
    /// Empty before the first sound.
    state: Vec<DynValue>,
    /// The state after `WARM_UP`.
    fresh: Vec<DynValue>,
}

fn zeros(input: &Outlet) -> ort::Result<DynValue> {
    let ValueType::Tensor { ty, shape, .. } = input.dtype() else { return Err(ort::Error::new("a state that is no tensor")) };
    let (shape, length) = (shape.clone(), shape.num_elements());
    Ok(match ty {
        TensorElementType::Int64 => Tensor::from_array((shape, vec![0i64; length]))?.into_dyn(),
        _ => Tensor::from_array((shape, vec![0f32; length]))?.into_dyn(),
    })
}

impl Detector {
    pub fn open(path: &Path) -> Result<Self, String> {
        let open = || -> ort::Result<Self> {
            let session = Session::builder()?.with_intra_threads(1)?.commit_from_file(path)?;
            let state = session.inputs().iter().skip(1).map(zeros).collect::<ort::Result<_>>()?;
            let mut detector = Self { session, state, fresh: Vec::new() };
            for _ in 0..WARM_UP {
                detector.step(&[0.0; CHUNK])?;
            }
            detector.fresh = mem::take(&mut detector.state);
            Ok(detector)
        };
        open().map_err(|e| e.to_string())
    }

    /// Forgets what it heard.
    pub fn reset(&mut self) {
        self.state.clear();
    }

    fn step(&mut self, chunk: &[f32]) -> ort::Result<f32> {
        let state = if self.state.is_empty() { &self.fresh } else { &self.state };
        let chunk = TensorRef::from_array_view(([1, chunk.len()], chunk))?;
        let inputs: Vec<SessionInputValue> = std::iter::once(chunk.into()).chain(state.iter().map(Into::into)).collect();
        let mut outputs = self.session.run(&inputs[..])?.into_iter().map(|(_, value)| value);
        drop(inputs);
        let score = outputs.next().ok_or_else(|| ort::Error::new("no score"))?;
        self.state = outputs.collect();
        score.try_extract_scalar()
    }

    /// The score of the word at the end of `CHUNK` samples between -1 and 1.
    pub fn feed(&mut self, chunk: &[f32]) -> Result<f32, String> {
        self.step(chunk).map_err(|e| e.to_string())
    }

    /// The scores of a whole recording. The first one is at sample `CHUNK`.
    pub fn scores(&mut self, audio: &[f32]) -> Result<Vec<f32>, String> {
        self.reset();
        audio.as_chunks::<CHUNK>().0.iter().map(|chunk| self.feed(chunk)).collect()
    }
}
