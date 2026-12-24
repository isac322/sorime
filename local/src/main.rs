//! Recognition with a model on this computer. Takes a `Job` as argument and 16 kHz mono s16 audio
//! on standard input. Writes a line per event: `R` ready, `P` interim text, `C` final text, `D` done
//! after the end of the audio, `E` error.
//!
//! The models take whole recordings, not streams. So the current utterance is recognized again and
//! again while it grows, and a last time after a pause.

use sorime::{
    i18n::{self, tr, trf},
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

/// Whether a text has letters that none of the languages use. For short audio the models sometimes
/// detect a language that the user does not speak.
fn is_foreign(text: &str, languages: &[String]) -> bool {
    let speaks = |codes: &[&str]| languages.iter().any(|l| codes.contains(&l.as_str()));
    !languages.is_empty()
        && text.chars().any(|c| match c {
            '\u{0370}'..='\u{03ff}' => !speaks(&["el"]),
            '\u{0400}'..='\u{052f}' => !speaks(&["ru", "uk", "bg", "sr", "mk", "be"]),
            '\u{0600}'..='\u{06ff}' => !speaks(&["ar", "fa", "ur"]),
            '\u{0900}'..='\u{097f}' => !speaks(&["hi", "mr"]),
            '\u{0e00}'..='\u{0e7f}' => !speaks(&["th"]),
            '\u{3040}'..='\u{30ff}' => !speaks(&["ja"]),
            '\u{4e00}'..='\u{9fff}' => !speaks(&["zh", "yue", "ja"]),
            '\u{ac00}'..='\u{d7a3}' => !speaks(&["ko"]),
            _ => false,
        })
}

struct Recognizer {
    session: Session,
    options: RunOptions,
    languages: Vec<String>,
    /// Used when the detected language cannot be right.
    fallback: Option<String>,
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
        let languages: Vec<_> = job.languages.iter().filter(|l| known.contains(l)).cloned().collect();
        // English words are recognized under every language, but not the other way round.
        let fallback = languages.iter().find(|l| *l != "en").or(languages.first()).cloned();
        let options = RunOptions {
            timestamps: TimestampKind::None,
            language: languages.first().filter(|_| job.languages.len() == 1).cloned(),
            transcript_style: if job.clean { TranscriptStyle::Clean } else { TranscriptStyle::Default },
            vocabulary: job.words.clone(),
            prompt: job.prompt.clone(),
            ..Default::default()
        };
        let mut recognizer = Self { session: model.session()?, options, languages: job.languages.clone(), fallback };
        // Prepares the graphics card, so that the first words do not have to wait.
        recognizer.run(&[0; RATE])?;
        Ok(recognizer)
    }

    fn run(&mut self, audio: &[i16]) -> Result<String, Error> {
        let audio: Vec<f32> = audio.iter().map(|s| f32::from(*s) / 32768.0).collect();
        let text = self.run_with(&audio, &self.options.clone())?;
        if self.options.language.is_none() && self.fallback.is_some() && is_foreign(&text, &self.languages) {
            let options = RunOptions { language: self.fallback.clone(), ..self.options.clone() };
            return self.run_with(&audio, &options);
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
    let job = std::env::args().nth(1).and_then(|job| serde_json::from_str::<Job>(&job).ok());
    let Some(job) = job else {
        eprintln!("This program is started by sorime.");
        return ExitCode::FAILURE;
    };
    let (sender, input) = mpsc::channel();
    // Always reads, so that the dictation never waits for the model.
    thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut data = vec![0; RATE / 1000 * 2 * 32];
        while stdin.read_exact(&mut data).is_ok() && sender.send(data.clone()).is_ok() {}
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

#[cfg(test)]
mod tests {
    use super::is_foreign;

    #[test]
    fn foreign_letters() {
        let speaks = |codes: &[&str]| codes.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert!(is_foreign("五年黑了。", &speaks(&["ko", "en"])));
        assert!(!is_foreign("오늘 deploy 했어, café?", &speaks(&["ko", "en"])));
        assert!(!is_foreign("五年", &speaks(&["ja"])));
        assert!(!is_foreign("五年", &[]), "without a choice every language is fine");
    }
}
