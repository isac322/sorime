//! Recognition with a model on this computer. Takes a `Job` as a line of JSON and
//! then 16 kHz mono s16 audio on standard input. Writes a line per event: `R` ready, `P` interim text, `C` final text, `D` done
//! after the end of the audio, `E` error.
//!
//! The models take whole recordings, not streams. So the current utterance is recognized again and
//! again while it grows, and a last time after a pause.

use sorime::{
    i18n::{self, tr, trf},
    languages,
    models::Job,
    vad::{self, Change, Pauses},
};
use std::{
    io::{Read, Write},
    process::ExitCode,
    sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use transcribe_cpp::{Backend, Error, Model, ModelOptions, RunOptions, Session, TimestampKind, TranscriptStyle};

const RATE: usize = 16000;
/// Samples of one frame of `Pauses`.
const FRAME: usize = RATE / 1000 * vad::FRAME_MS;
/// Bytes of 32 ms.
const BLOCK: usize = RATE / 1000 * 2 * 32;
/// Audio before the first detected speech that belongs to the utterance.
const LEAD: usize = RATE * 2 / 5;
/// Audio after the last speech.
const TAIL: usize = RATE / 5;
/// The models invent words for less audio than this.
const SHORTEST_INTERIM: usize = LEAD + RATE * 3 / 5;
/// The models are made for at most 30 seconds.
const LONGEST: usize = RATE * 28;
/// The end of a long utterance in which it is cut at the quietest place.
const CUT_WITHIN: usize = RATE * 8;

fn emit(kind: char, text: &str) {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = std::io::stdout().lock();
    // The dictation is gone when this fails, and then the input ends too.
    let _ = writeln!(out, "{kind}{text}").and_then(|()| out.flush());
}

struct Recognizer {
    session: Session,
    options: RunOptions,
    languages: Vec<String>,
    /// Tried one after the other when the detected language cannot be right.
    fallbacks: Vec<String>,
}

impl Recognizer {
    fn new(job: &Job) -> Result<Self, Error> {
        let backend = match job.device.as_deref() {
            Some("cpu") => Backend::Cpu,
            _ => Backend::Auto,
        };
        let model = Model::load_with(&job.model, &ModelOptions { backend, ..Default::default() })?;
        if job.device.as_deref() == Some("gpu") && model.device()?.kind == "cpu" {
            emit('E', &tr("No graphics card can be used. Choose another device in Sorime Settings."));
            std::process::exit(1);
        }
        let known = model.capabilities()?.languages;
        let languages = job.languages.iter().filter_map(|l| known.iter().find(|k| languages::base(k) == languages::base(l)));
        let mut fallbacks: Vec<_> = languages.cloned().collect();
        let only = fallbacks.first().filter(|_| job.languages.len() == 1).cloned();
        // Asked for a language with Latin letters, the models translate or transcribe all others.
        fallbacks.sort_by_key(|l| !languages::has_own_script(l));
        let options = RunOptions {
            timestamps: TimestampKind::None,
            language: only,
            transcript_style: if job.clean { TranscriptStyle::Clean } else { TranscriptStyle::Default },
            vocabulary: job.words.clone(),
            prompt: job.prompt.clone(),
            ..Default::default()
        };
        let mut recognizer = Self { session: model.session()?, options, languages: job.languages.clone(), fallbacks };
        // Prepares the graphics card, so that the first words do not have to wait.
        recognizer.run(&[0; RATE])?;
        Ok(recognizer)
    }

    fn run(&mut self, audio: &[i16]) -> Result<String, Error> {
        let audio: Vec<f32> = audio.iter().map(|s| f32::from(*s) / 32768.0).collect();
        let text = self.run_with(&audio, &self.options.clone())?;
        if self.options.language.is_none() && languages::is_foreign(&text, &self.languages) {
            for language in self.fallbacks.clone() {
                let options = RunOptions { language: Some(language), ..self.options.clone() };
                let other = self.run_with(&audio, &options)?;
                if !languages::is_foreign(&other, &self.languages) {
                    return Ok(other);
                }
            }
        }
        Ok(text)
    }

    fn run_with(&mut self, audio: &[f32], options: &RunOptions) -> Result<String, Error> {
        match self.session.run(audio, options) {
            Ok(transcript) => Ok(transcript.text),
            // Endless repetition, mostly in noise. The text before it is good.
            Err(e) => e.partial().map(|t| t.text.clone()).ok_or(e),
        }
    }
}

struct Utterances {
    pauses: Pauses,
    /// Audio of the current utterance, or the last moments of silence.
    audio: Vec<i16>,
    /// Probability of speech in each frame of `audio`.
    scores: Vec<f32>,
}

impl Utterances {
    fn feed(&mut self, data: &[u8]) -> Change {
        let from = self.audio.len();
        self.audio.extend(vad::samples(data));
        let change = self.pauses.feed(self.audio[from..].iter().copied(), |score| self.scores.push(score));
        if !self.pauses.speaking() && change == Change::None {
            // Whole frames, so that `scores` still fits.
            let excess = self.audio.len().saturating_sub(LEAD) / FRAME;
            self.drop_frames(excess);
        }
        change
    }

    fn drop_frames(&mut self, frames: usize) {
        let frames = frames.min(self.scores.len());
        self.audio.drain(..frames * FRAME);
        self.scores.drain(..frames);
    }

    /// Without the silence at the end.
    fn speech(&self, silent_ms: usize) -> &[i16] {
        let silence = (silent_ms * RATE / 1000).saturating_sub(TAIL);
        &self.audio[..self.audio.len().saturating_sub(silence)]
    }

    /// Number of frames up to the quietest place near the end.
    fn cut(&self) -> usize {
        let from = self.scores.len().saturating_sub(CUT_WITHIN / FRAME);
        // A short average ignores single quiet frames within a word.
        let quietest = self.scores[from..].windows(8).map(|w| w.iter().sum::<f32>()).enumerate();
        quietest.min_by(|a, b| a.1.total_cmp(&b.1)).map_or(self.scores.len(), |(i, _)| from + i + 4)
    }
}

fn recognize(job: &Job, input: &Receiver<Vec<u8>>) -> Result<(), Error> {
    // Chooses the code for this processor, if there is more than one. See `every-processor`.
    transcribe_cpp::init_backends_default()?;
    let mut recognizer = Recognizer::new(job)?;
    emit('R', "");
    let mut speech = Utterances { pauses: Pauses::new(job.silence_ms), audio: Vec::new(), scores: Vec::new() };
    let interval = Duration::from_millis(job.interval_ms);
    let mut next = Instant::now();
    // Text and length of the last interim result.
    let mut last = (String::new(), 0);
    let mut open = true;
    while open {
        let mut change = Change::None;
        // Takes all that arrived during the last recognition, but not beyond the end of an utterance.
        let mut wait = true;
        while change != Change::Ended && speech.audio.len() < LONGEST {
            let data = if wait {
                input.recv_timeout(Duration::from_secs(1)).map_err(|e| e == RecvTimeoutError::Disconnected)
            } else {
                input.try_recv().map_err(|e| e == TryRecvError::Disconnected)
            };
            wait = false;
            match data {
                Ok(data) => change = speech.feed(&data),
                Err(ended) => {
                    open = !ended;
                    break;
                }
            }
        }
        let speaking = speech.pauses.speaking();
        if change == Change::Ended || (!open && speaking) {
            let silent_ms = if speaking { speech.pauses.silent_ms() } else { job.silence_ms };
            let audio = speech.speech(silent_ms);
            // Nothing was said since the last interim result.
            let text = if last.1 >= audio.len() { std::mem::take(&mut last.0) } else { recognizer.run(audio)? };
            emit('C', &text);
            speech.drop_frames(usize::MAX);
        } else if speaking && speech.audio.len() >= LONGEST {
            let frames = speech.cut();
            let text = recognizer.run(&speech.audio[..frames * FRAME])?;
            emit('C', &text);
            speech.drop_frames(frames);
        } else {
            if speaking && job.interim && Instant::now() >= next {
                let audio = speech.speech(speech.pauses.silent_ms());
                if audio.len() > last.1.max(SHORTEST_INTERIM) {
                    last = (recognizer.run(audio)?, audio.len());
                    if !last.0.trim().is_empty() {
                        emit('P', &last.0);
                    }
                }
                next = Instant::now() + interval;
            }
            continue;
        }
        last = (String::new(), 0);
    }
    emit('D', "");
    Ok(())
}

fn main() -> ExitCode {
    i18n::init();
    transcribe_cpp::disable_logging();
    let mut line = String::new();
    let job = std::io::stdin().read_line(&mut line).ok().and_then(|_| serde_json::from_str::<Job>(&line).ok());
    let Some(job) = job else {
        eprintln!("This program is started by sorime.");
        return ExitCode::FAILURE;
    };
    let (sender, input) = mpsc::channel();
    // Always reads, so that the dictation never waits for the model.
    thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        // Whole samples. The rest of the last block counts too.
        let mut data = Vec::with_capacity(BLOCK);
        while stdin.by_ref().take(BLOCK as u64).read_to_end(&mut data).is_ok_and(|n| n > 0) && sender.send(data).is_ok() {
            data = Vec::with_capacity(BLOCK);
        }
    });
    let result = recognize(&job, &input);
    if let Err(e) = &result {
        emit('E', &trf("The local model failed: {}", e));
    }
    // Unloading takes time and frees nothing that the end of the process does not.
    let _ = std::io::stdout().flush();
    // SAFETY: skips only destructors.
    unsafe { libc::_exit(i32::from(result.is_err())) }
}
