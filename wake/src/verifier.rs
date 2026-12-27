//! The second look at a detection: does SenseVoice hear the word, or one that is similar?
use crate::CHUNK;
use ort::{session::Session, value::TensorRef};
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use sorime::{
    i18n::tr,
    languages,
    models::{self, SENSE_VOICE, SENSE_VOICE_TOKENS},
    near,
    text,
    wake::{RATE, Word},
};
use std::{collections::HashMap, f32::consts::PI, fs, sync::Arc};

/// Samples to hear after the detection.
pub const TAIL: usize = 3 * CHUNK;
/// Samples that the second look hears.
pub const WINDOW: usize = 2 * RATE as usize;

const FRAME: usize = 400;
const SHIFT: usize = 160;
const FFT: usize = 512;
const MELS: usize = 80;
/// Frames of sound in one frame of the model, and the distance between them.
const STACKED: usize = 7;
const STEP: usize = 6;
/// Frames in front of the speech that stand for the language, the emotion and the like.
const PROMPTS: usize = 4;
const BLANK: usize = 0;

/// Loudness in bands that are spaced like the ear hears, as Kaldi computes it.
struct Fbank {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// First bin and weights of each band.
    bands: Vec<(usize, Vec<f32>)>,
}

impl Fbank {
    fn new() -> Self {
        let mel = |hertz: f32| 1127.0 * (1.0 + hertz / 700.0).ln();
        let (low, high) = (mel(20.0), mel(RATE as f32 / 2.0));
        let width = (high - low) / (MELS + 1) as f32;
        let band = |i: usize| {
            let left = low + i as f32 * width;
            let weight = |bin: usize| {
                let up = (mel((bin * RATE as usize) as f32 / FFT as f32) - left) / width;
                up.min(2.0 - up).max(0.0)
            };
            let first = (0..FFT / 2).find(|b| weight(*b) > 0.0).unwrap_or(0);
            (first, (first..FFT / 2).map(weight).take_while(|w| *w > 0.0).collect())
        };
        Self {
            fft: FftPlanner::new().plan_fft_forward(FFT),
            window: (0..FRAME).map(|i| 0.54 - 0.46 * (2.0 * PI * i as f32 / (FRAME - 1) as f32).cos()).collect(),
            bands: (0..MELS).map(band).collect(),
        }
    }

    fn compute(&self, audio: &[f32]) -> Vec<[f32; MELS]> {
        let mut spectrum = vec![Complex::default(); FFT];
        let frame = |frame: &[f32]| {
            let mean = frame.iter().sum::<f32>() / FRAME as f32;
            spectrum.fill(Complex::default());
            for i in 0..FRAME {
                let before = frame[i.saturating_sub(1)] - mean;
                spectrum[i].re = (frame[i] - mean - 0.97 * before) * self.window[i];
            }
            self.fft.process(&mut spectrum);
            std::array::from_fn(|i| {
                let (first, weights) = &self.bands[i];
                let energy: f32 = weights.iter().zip(&spectrum[*first..]).map(|(w, bin)| w * bin.norm_sqr()).sum();
                energy.max(f32::EPSILON).ln()
            })
        };
        audio.windows(FRAME).step_by(SHIFT).map(frame).collect()
    }
}

/// The tokens that spell a word. Node 0 is before the word, and each token leads to a later node.
struct Spelling {
    nodes: usize,
    /// Start, end and id, ordered by the start.
    tokens: Vec<(usize, usize, usize)>,
}

impl Spelling {
    /// None if the model has no tokens for a letter.
    fn new(word: &str, ids: &HashMap<String, Vec<usize>>) -> Option<Self> {
        let word = word.to_lowercase();
        let (mut tokens, mut nodes) = (Vec::new(), 0);
        for part in word.split(|c| !text::is_letter(c)).filter(|p| !p.is_empty()) {
            let ends: Vec<usize> = part.char_indices().map(|(i, _)| i).chain([part.len()]).collect();
            for (i, start) in ends[..ends.len() - 1].iter().enumerate() {
                let mut found = false;
                for (k, end) in ends.iter().enumerate().skip(i + 1) {
                    let piece = &part[*start..*end];
                    // Letters of an alphabet share tokens. Characters that are syllables have
                    // their own, and with those alone all words of a length compare fairly.
                    if k > i + 1 && !piece.chars().all(text::is_latin) {
                        break;
                    }
                    let first = format!("\u{2581}{piece}");
                    let first = ids.get(&first).filter(|_| i == 0 && piece.chars().all(text::is_latin));
                    for id in ids.get(piece).into_iter().chain(first).flatten() {
                        tokens.push((nodes + i, nodes + k, *id));
                        found = true;
                    }
                }
                if !found {
                    return None;
                }
            }
            nodes += ends.len() - 1;
        }
        (nodes > 0).then_some(Self { nodes, tokens })
    }

    /// The best path of the word anywhere in the frames. It goes through a blank between two equal
    /// tokens, as CTC demands.
    fn best(&self, frames: &[&[f32]]) -> f32 {
        const NEVER: f32 = -1e9;
        // The best paths that end in a blank at a node, and in a token.
        let mut blanks = vec![NEVER; self.nodes + 1];
        let mut inside = vec![NEVER; self.tokens.len()];
        let (mut next_blanks, mut next_inside) = (blanks.clone(), inside.clone());
        let mut best = NEVER;
        for frame in frames {
            next_blanks.copy_from_slice(&blanks);
            for ((_, end, _), score) in self.tokens.iter().zip(&inside) {
                next_blanks[*end] = next_blanks[*end].max(*score);
            }
            for (i, (start, _, id)) in self.tokens.iter().enumerate() {
                // The word may start in any frame.
                let entry = if *start == 0 { 0.0 } else { blanks[*start] };
                let before = self.tokens[..i].iter().zip(&inside).filter(|((_, end, other), _)| end == start && other != id);
                next_inside[i] = before.map(|(_, s)| *s).fold(entry.max(inside[i]), f32::max) + frame[*id];
            }
            next_blanks.iter_mut().for_each(|b| *b += frame[BLANK]);
            std::mem::swap(&mut blanks, &mut next_blanks);
            std::mem::swap(&mut inside, &mut next_inside);
            for ((_, end, _), score) in self.tokens.iter().zip(&inside) {
                if *end == self.nodes {
                    best = best.max(*score);
                }
            }
        }
        best
    }
}

pub struct Verifier {
    session: Session,
    fbank: Fbank,
    mean: Vec<f32>,
    scale: Vec<f32>,
    language: i32,
    style: i32,
    word: Spelling,
    near: Vec<Spelling>,
    /// By id.
    tokens: Vec<String>,
}

impl Verifier {
    /// None if the model does not know the language or the letters of the word.
    pub fn open(word: &Word) -> Result<Option<Self>, String> {
        // Its files are downloaded only for the languages that it knows.
        if !models::has_second_look(languages::base(&word.language)) {
            return Ok(None);
        }
        let file = |id| models::model(id).filter(|m| m.is_downloaded()).map(|m| m.path()).ok_or_else(|| tr("The model is not downloaded yet. Download it in Sorime Settings."));
        let (model, tokens) = (file(SENSE_VOICE)?, file(SENSE_VOICE_TOKENS)?);
        let tokens = fs::read_to_string(tokens).map_err(|e| e.to_string())?;
        let mut ids: HashMap<String, Vec<usize>> = HashMap::new();
        let mut texts = Vec::new();
        for (token, id) in tokens.lines().filter_map(|l| l.rsplit_once(' ')) {
            let Ok(id) = id.parse::<usize>() else { continue };
            ids.entry(token.to_lowercase()).or_default().push(id);
            // They are in the order of their ids.
            if id != texts.len() {
                return Err("not the tokens of SenseVoice".into());
            }
            texts.push(token.to_owned());
        }
        let Some(spelling) = Spelling::new(&word.text, &ids) else { return Ok(None) };
        let near = near::variants(word).iter().filter_map(|w| Spelling::new(w, &ids)).collect();
        // Weights in the order that is fastest take a second place in memory, for 10 ms per look.
        let session = || -> ort::Result<Session> { Session::builder()?.with_intra_threads(2)?.with_prepacking(false)?.commit_from_file(model) };
        let session = session().map_err(|e| e.to_string())?;
        let (mean, scale, language, style);
        {
            let metadata = session.metadata().map_err(|e| e.to_string())?;
            let numbers = |key: &str| -> Option<Vec<f32>> { metadata.custom(key)?.split(',').map(|n| n.trim().parse().ok()).collect() };
            let number = |key: &str| metadata.custom(key)?.parse::<i32>().ok();
            language = number(&format!("lang_{}", languages::base(&word.language)));
            let known = numbers("neg_mean").zip(numbers("inv_stddev")).zip(number("without_itn"));
            ((mean, scale), style) = known.filter(|((m, s), _)| m.len() == MELS * STACKED && s.len() == m.len()).ok_or("not a SenseVoice model")?;
        }
        let Some(language) = language else { return Ok(None) };
        let mut verifier = Self { session, fbank: Fbank::new(), mean, scale, language, style, word: spelling, near, tokens: texts };
        // The first look is slow.
        verifier.margin(&[0.0; WINDOW], WINDOW - TAIL)?;
        Ok(Some(verifier))
    }

    fn features(&self, audio: &[f32]) -> Vec<f32> {
        // Every recording is equally loud for the model.
        let peak = audio.iter().fold(0.0f32, |p, s| p.max(s.abs())) + 1e-6;
        let audio: Vec<f32> = audio.iter().map(|s| s / peak * 0.5 * 32768.0).collect();
        let frames = self.fbank.compute(&audio);
        let Some(last) = frames.len().checked_sub(1) else { return Vec::new() };
        // Three more frames at the start, and as many at the end as the last step needs.
        let padded = frames.len() + STACKED / 2 + STEP;
        let steps = (padded - STACKED) / STEP + 1;
        let stacked = (0..steps).flat_map(|s| (0..STACKED).map(move |i| s * STEP + i)).flat_map(|i| frames[i.saturating_sub(STACKED / 2).min(last)]);
        stacked.zip(self.mean.iter().zip(&self.scale).cycle()).map(|(f, (mean, scale))| (f + mean) * scale).collect()
    }

    /// How much better the word fits than the most similar other one, for the detection at sample
    /// `hit` of `audio`. The audio goes on for `TAIL` if possible.
    pub fn margin(&mut self, audio: &[f32], hit: usize) -> Result<f32, String> {
        let end = (hit + TAIL).min(audio.len());
        // Counted from where the end should be: a recording can end too early.
        let start = (hit + TAIL).saturating_sub(WINDOW);
        let features = self.features(&audio[start.min(end)..end]);
        if features.is_empty() {
            return Err("no sound".into());
        }
        let Self { word, near, .. } = self;
        let compare = |logits: &mut [f32], tokens: usize| {
            // Relative to the best token of each frame, so that no path is better than what is heard.
            let frames: Vec<&[f32]> = logits
                .chunks_exact_mut(tokens)
                .map(|frame| {
                    let top = frame.iter().copied().fold(f32::MIN, f32::max);
                    frame.iter_mut().for_each(|v| *v -= top);
                    &*frame
                })
                .collect();
            // Without similar words the best other one is whatever the model hears.
            let near = near.iter().map(|n| n.best(&frames)).reduce(f32::max).unwrap_or(0.0);
            word.best(&frames) - near
        };
        infer(&mut self.session, &features, self.language, self.style, compare).map_err(|e| e.to_string())
    }

    /// What the model hears in the whole recording.
    pub fn hear(&mut self, audio: &[f32]) -> Result<String, String> {
        let features = self.features(audio);
        if features.is_empty() {
            return Ok(String::new());
        }
        let texts = &self.tokens;
        let read = |logits: &mut [f32], tokens: usize| {
            let best = logits.chunks_exact(tokens).map(|frame| (0..tokens).max_by(|a, b| frame[*a].total_cmp(&frame[*b])).unwrap_or(BLANK));
            spell(best, texts)
        };
        infer(&mut self.session, &features, self.language, self.style, read).map_err(|e| e.to_string())
    }
}

/// `read` gets the values of all tokens for each frame of speech, and the number of tokens.
fn infer<T>(session: &mut Session, features: &[f32], language: i32, style: i32, read: impl FnOnce(&mut [f32], usize) -> T) -> ort::Result<T> {
    let frames = features.len() / (MELS * STACKED);
    let (length, language, style) = ([frames as i32], [language], [style]);
    let inputs = ort::inputs![
        TensorRef::from_array_view(([1, frames, MELS * STACKED], features))?,
        TensorRef::from_array_view(([1], &length[..]))?,
        TensorRef::from_array_view(([1], &language[..]))?,
        TensorRef::from_array_view(([1], &style[..]))?,
    ];
    let mut outputs = session.run(inputs)?;
    let (shape, logits) = outputs[0].try_extract_tensor_mut::<f32>()?;
    let tokens = shape[2] as usize;
    Ok(read(&mut logits[PROMPTS * tokens..], tokens))
}

/// The text of the best token of each frame. A token that goes on is there once.
fn spell(best: impl Iterator<Item = usize>, texts: &[String]) -> String {
    let (mut text, mut before) = (String::new(), BLANK);
    for id in best {
        if id != before && id != BLANK {
            // Marks such as `<|ko|>` are no speech.
            text.extend(texts.get(id).map(String::as_str).filter(|t| !(t.starts_with("<|") && t.ends_with("|>"))));
        }
        before = id;
    }
    text.replace('\u{2581}', " ").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_without_a_second_look_needs_no_files() {
        for voices in models::VOICES.iter().filter(|v| !models::has_second_look(v.language)) {
            let word = Word { text: "Sorime".into(), language: voices.language.into() };
            assert!(matches!(Verifier::open(&word), Ok(None)), "{}", voices.language);
            let files = models::training(voices.language);
            assert!(files.iter().all(|m| ![SENSE_VOICE, SENSE_VOICE_TOKENS].contains(&m.id)), "{}", voices.language);
        }
    }

    #[test]
    fn the_loudness_is_that_of_kaldi() {
        let audio: Vec<f32> = (0..720).map(|i| 8000.0 * (i as f32 * i as f32 * 0.0007).sin() + 500.0).collect();
        let frames = Fbank::new().compute(&audio);
        // From torchaudio.compliance.kaldi.fbank.
        let expected: [[f32; 4]; 3] = [[14.2614, 22.5214, 12.0430, 8.6250], [12.9288, 18.4136, 14.3092, 11.4166], [12.2416, 12.8128, 17.5580, 13.6572]];
        assert_eq!(frames.len(), expected.len());
        for (frame, expected) in frames.iter().zip(expected) {
            for (value, expected) in [0, 20, 50, 79].map(|i| frame[i]).into_iter().zip(expected) {
                assert!((value - expected).abs() < 1e-3, "{value} instead of {expected}");
            }
        }
    }

    #[test]
    fn the_best_path_uses_every_spelling() {
        let ids = [("<blank>", 0), ("a", 1), ("\u{2581}ab", 2), ("b", 3), ("가", 4), ("나", 5), ("가나", 6)];
        let ids = ids.map(|(t, i)| (t.to_owned(), vec![i])).into();
        let best = |word: &str, frames: &[[f32; 7]]| {
            let frames: Vec<&[f32]> = frames.iter().map(|f| &f[..]).collect();
            Spelling::new(word, &ids).map(|s| s.best(&frames))
        };
        let frame = |id: usize| std::array::from_fn(|i| if i == id { 0.0 } else { -(i as f32) - 1.0 });
        assert_eq!(best("AB", &[frame(0), frame(2), frame(0)]), Some(0.0), "one token, in any case");
        assert_eq!(best("ab", &[frame(1), frame(3)]), Some(0.0), "letter by letter");
        assert_eq!(best("a a", &[frame(1), frame(1)]), Some(-1e9 + 0.0), "the same token twice needs a blank");
        assert_eq!(best("a a", &[frame(1), frame(0), frame(1)]), Some(0.0));
        assert_eq!(best("가나", &[frame(4), frame(5)]), Some(0.0));
        assert!(best("가나", &[frame(6)]).unwrap() < -1e8, "syllables stay alone");
        assert_eq!(best("az", &[frame(1)]), None, "no token for a letter");
    }

    #[test]
    fn what_is_heard_becomes_text() {
        let texts = ["<unk>", "\u{2581}hel", "l", "o", "<|en|>", "\u{2581}가", "나"].map(String::from);
        assert_eq!(spell([4, 0, 1, 1, 2, 0, 2, 3, 3, 0, 5, 6, 0].into_iter(), &texts), "helllo 가나");
        assert_eq!(spell([0, 0].into_iter(), &texts), "");
    }
}
