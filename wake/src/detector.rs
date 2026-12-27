//! The trained model of a wake word. It hears the sound in pieces and remembers what it needs.
use std::{path::Path, sync::Arc};
use tract_onnx::{prelude::*, tract_core::internal::TractErrorContext};

/// Samples that the model hears at a time.
pub const CHUNK: usize = 1280;
/// Pieces of silence before the first sound, as in the training.
const WARM_UP: usize = 25;

#[derive(Clone)]
pub struct Detector {
    model: Arc<TypedRunnableModel>,
    state: Vec<TValue>,
    /// The state after `WARM_UP`.
    fresh: Vec<TValue>,
}

impl Detector {
    pub fn open(path: &Path) -> Result<Self, String> {
        let open = || -> TractResult<Self> {
            let model = tract_onnx::onnx().model_for_path(path)?.into_optimized()?.into_runnable()?;
            let state = (1..model.model().inputs.len()).map(|i| {
                let fact = model.model().input_fact(i)?;
                let shape = fact.shape.as_concrete().context("a state of unknown size")?;
                Ok(Tensor::zero_dt(fact.datum_type, shape)?.into_tvalue())
            });
            let state = state.collect::<TractResult<_>>()?;
            let mut detector = Self { model, state, fresh: Vec::new() };
            for _ in 0..WARM_UP {
                detector.step(&[0.0; CHUNK])?;
            }
            detector.fresh.clone_from(&detector.state);
            Ok(detector)
        };
        open().map_err(|e| format!("{e:#}"))
    }

    /// Forgets what it heard.
    pub fn reset(&mut self) {
        self.state.clone_from(&self.fresh);
    }

    fn step(&mut self, chunk: &[f32]) -> TractResult<f32> {
        let chunk = Tensor::from_shape(&[1, chunk.len()], chunk)?.into_tvalue();
        let inputs = std::iter::once(chunk).chain(self.state.drain(..)).collect();
        let mut outputs = self.model.run(inputs)?.into_iter();
        let score = outputs.next().context("no score")?;
        self.state = outputs.collect();
        score.cast_to_scalar::<f32>()
    }

    /// The score of the word at the end of `CHUNK` samples between -1 and 1.
    pub fn feed(&mut self, chunk: &[f32]) -> Result<f32, String> {
        self.step(chunk).map_err(|e| format!("{e:#}"))
    }

    /// The scores of a whole recording. The first one is at sample `CHUNK`.
    pub fn scores(&mut self, audio: &[f32]) -> Result<Vec<f32>, String> {
        self.reset();
        audio.as_chunks::<CHUNK>().0.iter().map(|chunk| self.feed(chunk)).collect()
    }
}
