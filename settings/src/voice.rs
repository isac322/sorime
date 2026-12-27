//! State of the wake words in the window: the list, the recording of the user, the training and the listener.
use crate::listener::{self, Command as Ask, State};
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use serde_json::json;
use sorime::{
    config::{self, Config, Mode},
    i18n::{self, trf},
    models, reading, sentences,
    vad::{self, Change, Pauses},
    wake::{self, Entry, Progress, RATE, Stage, Word},
};
use std::{
    env, fs,
    io::{Read, Seek, SeekFrom},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// Recordings that a training should have, with the word and without it. With fewer the word is harder to find.
const WANTED: i32 = 30;
/// Silence that ends a recording by itself.
const PAUSE_MS: usize = 900;
/// Audio kept before the first speech.
const LEAD: usize = RATE as usize * 3 / 10;
/// A recording without speech ends after this many samples.
const LONGEST: usize = RATE as usize * 12;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, mode)]
        #[qproperty(QString, words)]
        #[qproperty(QString, chosen)]
        #[qproperty(i32, silence_ms)]
        #[qproperty(i32, wanted)]
        #[qproperty(QStringList, languages)]
        #[qproperty(QString, state)]
        #[qproperty(QString, message)]
        #[qproperty(f64, level)]
        #[qproperty(f64, score)]
        #[qproperty(bool, recording)]
        #[qproperty(f64, recording_level)]
        #[qproperty(QString, recording_problem)]
        #[qproperty(QString, training)]
        #[qproperty(QString, stage)]
        #[qproperty(f64, progress)]
        #[qproperty(i32, minutes_left)]
        #[qproperty(QString, error)]
        type Voice = super::VoiceRust;

        /// A wake word was heard. Not accepted: it was a similar word.
        #[qsignal]
        fn heard(self: Pin<&mut Self>, accepted: bool);
        /// A sentence was recorded and stored.
        #[qsignal]
        fn recorded(self: Pin<&mut Self>);

        #[qinvokable]
        fn reload(self: Pin<&mut Self>);

        /// The listener reads the settings file again, after a change that `Voice` did not make.
        #[qinvokable]
        fn apply(&self);

        /// `button` or `wake`. Starts or ends the listener.
        #[qinvokable]
        fn choose_mode(self: Pin<&mut Self>, mode: &QString);
        /// Returns the id of the new word, empty if it could not be added.
        #[qinvokable]
        fn add(self: Pin<&mut Self>, text: &QString, language: &QString) -> QString;
        #[qinvokable]
        fn choose(self: Pin<&mut Self>, id: &QString);
        #[qinvokable]
        fn remove(self: Pin<&mut Self>, id: &QString);
        #[qinvokable]
        fn change_silence(self: Pin<&mut Self>, ms: i32);
        /// What to read aloud for a recording, with the word or without it.
        #[qinvokable]
        fn sentence(&self, id: &QString, with_word: bool, index: i32) -> QString;
        #[qinvokable]
        fn record(self: Pin<&mut Self>, id: &QString, with_word: bool);
        #[qinvokable]
        fn stop_recording(self: Pin<&mut Self>);
        #[qinvokable]
        fn remove_last_recording(self: Pin<&mut Self>, id: &QString, with_word: bool);
        #[qinvokable]
        fn has_second_look(&self, language: &QString) -> bool;
        /// Bytes that a training of this word has to download first.
        #[qinvokable]
        fn download_size(&self, id: &QString) -> f64;
        #[qinvokable]
        fn train(self: Pin<&mut Self>, id: &QString);
        #[qinvokable]
        fn stop_training(self: Pin<&mut Self>);
        #[qinvokable]
        fn pause(self: Pin<&mut Self>, paused: bool);
        /// The page shows the level, and hits start no dictation while `testing`.
        #[qinvokable]
        fn watch(self: Pin<&mut Self>, watching: bool, testing: bool);
    }

    impl cxx_qt::Threading for Voice {}
}

#[derive(Default)]
pub struct VoiceRust {
    /// `button`, `wake`, or empty before the first choice.
    mode: QString,
    /// JSON list of the words.
    words: QString,
    chosen: QString,
    silence_ms: i32,
    wanted: i32,
    /// Base codes in which a word can be trained.
    languages: QStringList,
    /// Property `State` of the listener.
    state: QString,
    message: QString,
    level: f64,
    score: f64,
    recording: bool,
    recording_level: f64,
    /// Why the last recording was not stored.
    recording_problem: QString,
    /// Id of the word that is being trained.
    training: QString,
    stage: QString,
    progress: f64,
    /// Below 0: unknown.
    minutes_left: i32,
    error: QString,
    stop_recording: Arc<AtomicBool>,
    following: Arc<AtomicBool>,
    listener: Option<listener::Handle>,
}

fn sibling(name: &str) -> PathBuf {
    let sibling = env::current_exe().ok().map(|p| p.with_file_name(name)).filter(|p| p.exists());
    sibling.unwrap_or_else(|| name.into())
}

fn words() -> String {
    let words = Entry::all(&wake::dir()).into_iter().map(|e| {
        let measured = e.trained.as_ref().map(|t| &t.measured);
        json!({
            "id": e.id,
            "text": e.word.text,
            "language": e.word.language,
            "recordings": e.recordings().len(),
            "others": e.others().len(),
            "trained": e.trained.is_some(),
            "secondLook": e.trained.as_ref().is_some_and(|t| t.margin.is_some()),
            "ownFound": measured.map_or(0, |m| m.own_found),
            "ownTotal": measured.map_or(0, |m| m.own_total),
            "othersFound": measured.map_or(0, |m| m.others_found),
            "othersTotal": measured.map_or(0, |m| m.others_total),
            "falseAlarms": measured.map_or(0, |m| m.false_alarms),
            "hours": measured.map_or(0.0, |m| m.hours),
            "started": e.dir.join("progress.jsonl").exists(),
        })
    });
    json!(words.collect::<Vec<_>>()).to_string()
}

/// The pid of a running training.
fn trainer(dir: &Path) -> Option<i32> {
    let mut lock = fs::File::open(dir.join("training.lock")).ok()?;
    if lock.try_lock().is_ok() {
        return None;
    }
    let mut pid = String::new();
    lock.read_to_string(&mut pid).ok()?;
    pid.trim().parse().ok().filter(|pid| *pid > 0)
}

/// A mono 16-bit file.
fn save_wav(path: &Path, samples: &[i16]) -> std::io::Result<()> {
    let bytes = (samples.len() * 2) as u32;
    let mut file = Vec::with_capacity(44 + bytes as usize);
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend([1, 0, 1, 0]);
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend([2, 0, 16, 0]);
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    file.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    fs::write(path, file)
}

fn microphone(source: Option<&str>) -> Result<Child, String> {
    let mut command = Command::new("pw-record");
    command.args(["--raw", &format!("--rate={RATE}"), "--channels=1", "--format=s16"]);
    if let Some(source) = source {
        command.args(["--target", source]);
    }
    let child = command.arg("-").stdout(Stdio::piped()).spawn();
    child.map_err(|e| trf("Could not run pw-record: {}", e))
}

/// Records one sentence. It ends by itself after a pause. None: stopped by the user.
fn sentence_audio(source: Option<&str>, stop: &AtomicBool, mut level: impl FnMut(f64)) -> Result<Option<Vec<i16>>, String> {
    let mut child = microphone(source)?;
    let mut out = child.stdout.take().expect("stdout is piped");
    let (mut audio, mut pauses) = (Vec::<i16>::new(), Pauses::new(PAUSE_MS));
    let (mut started, mut peak) = (None, 0);
    let mut data = vec![0; RATE as usize / 20 * 2];
    let result = loop {
        if stop.load(Ordering::Relaxed) {
            break Ok(None);
        }
        if out.read_exact(&mut data).is_err() {
            break Err(i18n::tr("The recording stopped. Check the microphone."));
        }
        let from = audio.len();
        audio.extend(vad::samples(&data));
        let loudest = audio[from..].iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        peak = peak.max(loudest);
        // -60 dB is empty.
        level((1.0 + (f64::from(loudest.max(1)) / 32768.0).log10() / 3.0).clamp(0.0, 1.0));
        match pauses.feed(audio[from..].iter().copied(), |_| {}) {
            Change::Started => {
                started.get_or_insert(from.saturating_sub(LEAD));
            }
            Change::Ended => break Ok(started),
            Change::None => {}
        }
        if audio.len() > LONGEST {
            break Ok(started);
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    match result? {
        Some(from) if peak >= i16::MAX as u16 - 1 => {
            drop(audio.drain(..from));
            Err(i18n::tr("That was too loud and is distorted. Speak a little further from the microphone."))
        }
        Some(from) => Ok(Some(audio.split_off(from))),
        None if stop.load(Ordering::Relaxed) => Ok(None),
        None => Err(i18n::tr("Nothing was heard. Check the microphone and try again.")),
    }
}

impl qobject::Voice {
    fn reload(mut self: Pin<&mut Self>) {
        self.as_mut().set_wanted(WANTED);
        self.as_mut().set_languages(sentences::languages().map(QString::from).collect());
        if let Ok(c) = Config::load(&config::path()) {
            let mode = c.mode.map_or("", |m| if m == Mode::Wake { "wake" } else { "button" });
            self.as_mut().set_mode(QString::from(mode));
            self.as_mut().set_chosen(QString::from(&c.wake.word));
            self.as_mut().set_silence_ms(c.wake.silence_ms as i32);
        }
        self.as_mut().set_words(QString::from(&words()));
        // The training of the first word may have ended while the window was closed.
        if self.chosen.is_empty() && self.mode.to_string() == "wake" {
            let trained: Vec<_> = Entry::all(&wake::dir()).into_iter().filter(|e| e.trained.is_some()).collect();
            if let [only] = &trained[..] {
                return self.choose(&QString::from(&only.id));
            }
        }
        if self.training.is_empty() {
            let running = Entry::all(&wake::dir()).into_iter().find(|e| trainer(&e.dir).is_some());
            if let Some(entry) = running {
                self.as_mut().follow(entry);
            }
        }
        if self.listener.is_none() {
            let qt = self.qt_thread();
            let handle = listener::connect(move |state| {
                let _ = qt.queue(move |this| this.show(state));
            });
            self.as_mut().rust_mut().listener = Some(handle);
        }
    }

    /// Changes the settings file. The window of the other settings reads it again when it needs it.
    fn change(mut self: Pin<&mut Self>, change: impl FnOnce(&mut Config)) -> bool {
        let path = config::path();
        let result = Config::load(&path).and_then(|mut c| {
            change(&mut c);
            c.save(&path).map_err(|e| trf("Could not save: {}", e))
        });
        self.as_mut().set_error(QString::from(result.as_ref().err().map_or("", String::as_str)));
        if result.is_ok() {
            self.as_mut().reload();
            self.ask(Ask::Reload);
        }
        result.is_ok()
    }

    fn apply(&self) {
        self.ask(Ask::Reload);
    }

    fn ask(&self, command: Ask) {
        if let Some(listener) = &self.listener {
            listener.ask(command);
        }
    }

    fn show(mut self: Pin<&mut Self>, state: State) {
        match state {
            State::Is { state, message } => {
                self.as_mut().set_state(QString::from(&state));
                self.set_message(QString::from(&message));
            }
            State::Level { level, score } => {
                self.as_mut().set_level(level);
                self.set_score(score);
            }
            State::Heard(accepted) => self.heard(accepted),
        }
    }

    fn choose_mode(mut self: Pin<&mut Self>, mode: &QString) {
        let mode = if mode.to_string() == "wake" { Mode::Wake } else { Mode::Button };
        if mode == Mode::Button {
            self.ask(Ask::Quit);
        }
        if self.as_mut().change(|c| c.mode = Some(mode))
            && let Err(e) = listener::autostart(mode == Mode::Wake, &sibling("sorime-wake"))
        {
            self.set_error(QString::from(&trf("Could not start it: {}", e)));
        }
    }

    fn add(mut self: Pin<&mut Self>, text: &QString, language: &QString) -> QString {
        let text = text.to_string().split_whitespace().collect::<Vec<_>>().join(" ");
        match Entry::create(&wake::dir(), Word { text, language: language.to_string() }) {
            Ok(entry) => {
                self.set_words(QString::from(&words()));
                QString::from(&entry.id)
            }
            Err(e) => {
                self.as_mut().set_error(QString::from(&trf("Could not save: {}", e)));
                QString::default()
            }
        }
    }

    fn choose(self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        self.change(|c| c.wake.word = id);
    }

    fn remove(mut self: Pin<&mut Self>, id: &QString) {
        if self.training == *id {
            self.as_mut().stop_training();
        }
        if self.chosen == *id {
            self.as_mut().change(|c| c.wake.word.clear());
        }
        let result = Entry::load(&wake::dir(), &id.to_string()).and_then(Entry::remove);
        if let Err(e) = result {
            self.as_mut().set_error(QString::from(&e.to_string()));
        }
        self.set_words(QString::from(&words()));
    }

    fn change_silence(self: Pin<&mut Self>, ms: i32) {
        self.change(|c| c.wake.silence_ms = ms.max(500) as usize);
    }

    fn sentence(&self, id: &QString, with_word: bool, index: i32) -> QString {
        let Ok(entry) = Entry::load(&wake::dir(), &id.to_string()) else { return QString::default() };
        QString::from(&to_read(&entry, with_word, index as usize))
    }

    fn record(mut self: Pin<&mut Self>, id: &QString, with_word: bool) {
        let Ok(entry) = Entry::load(&wake::dir(), &id.to_string()) else { return };
        if self.recording {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().stop_recording = stop.clone();
        self.as_mut().set_recording_problem(QString::default());
        self.as_mut().set_recording(true);
        // Its own words must not start a dictation.
        self.ask(Ask::Testing(true));
        let source = Config::load(&config::path()).ok().and_then(|c| c.source);
        let qt = self.qt_thread();
        thread::spawn(move || {
            let audio = sentence_audio(source.as_deref(), &stop, |level| {
                let _ = qt.queue(move |this| this.set_recording_level(level));
            });
            let result = audio.and_then(|audio| {
                let Some(audio) = audio else { return Ok(false) };
                let index = recordings(&entry, with_word).len();
                let directory = entry.dir.join(if with_word { "recordings" } else { "others" });
                let file = directory.join(format!("{index:03}"));
                let text = fs::create_dir_all(&directory).and_then(|()| fs::write(file.with_extension("txt"), to_read(&entry, with_word, index)));
                text.and_then(|()| save_wav(&file.with_extension("wav"), &audio)).map_err(|e| trf("Could not save: {}", e))?;
                Ok(true)
            });
            let _ = qt.queue(move |mut this| {
                this.as_mut().set_recording(false);
                this.as_mut().set_recording_level(0.0);
                this.ask(Ask::Testing(false));
                this.as_mut().set_words(QString::from(&words()));
                match result {
                    Ok(true) => this.recorded(),
                    Ok(false) => {}
                    Err(e) => this.set_recording_problem(QString::from(&e)),
                }
            });
        });
    }

    fn stop_recording(self: Pin<&mut Self>) {
        self.stop_recording.store(true, Ordering::Relaxed);
    }

    fn remove_last_recording(mut self: Pin<&mut Self>, id: &QString, with_word: bool) {
        let last = Entry::load(&wake::dir(), &id.to_string()).ok().and_then(|e| recordings(&e, with_word).pop());
        if let Some(last) = last {
            let removed = fs::remove_file(&last).and_then(|()| fs::remove_file(last.with_extension("txt")));
            if let Err(e) = removed {
                self.as_mut().set_error(QString::from(&e.to_string()));
            }
            self.set_words(QString::from(&words()));
        }
    }

    fn has_second_look(&self, language: &QString) -> bool {
        models::has_second_look(&language.to_string())
    }

    fn download_size(&self, id: &QString) -> f64 {
        let Ok(entry) = Entry::load(&wake::dir(), &id.to_string()) else { return 0.0 };
        let files = models::training(&entry.word.language).into_iter().filter(|f| !f.is_downloaded());
        files.map(|f| f.bytes as f64).sum()
    }

    fn train(mut self: Pin<&mut Self>, id: &QString) {
        if !self.training.is_empty() {
            return;
        }
        let program = sibling("sorime-train");
        if !program.is_file() {
            self.set_error(QString::from(&i18n::tr("Sorime was built without the training of wake words.")));
            return;
        }
        let started = Entry::load(&wake::dir(), &id.to_string()).and_then(|entry| {
            let output = fs::File::create(entry.dir.join("progress.jsonl"))?;
            // In its own session it goes on when the window is closed.
            let mut command = Command::new(program);
            command.arg(&entry.id).stdin(Stdio::null()).stdout(output);
            // SAFETY: setsid is safe between fork and exec.
            unsafe { command.pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }) };
            let mut child = command.spawn()?;
            thread::spawn(move || child.wait());
            Ok(entry)
        });
        match started {
            Ok(entry) => {
                self.as_mut().set_error(QString::default());
                self.follow(entry);
            }
            Err(e) => self.set_error(QString::from(&trf("Could not start it: {}", e))),
        }
    }

    /// Shows the progress that a training writes to its file.
    fn follow(mut self: Pin<&mut Self>, entry: Entry) {
        self.as_mut().set_training(QString::from(&entry.id));
        self.as_mut().set_stage(QString::default());
        self.as_mut().set_progress(0.0);
        self.as_mut().set_minutes_left(-1);
        let following = Arc::new(AtomicBool::new(true));
        self.as_mut().rust_mut().following = following.clone();
        let qt = self.qt_thread();
        thread::spawn(move || {
            let (mut read, mut idle) = (0, 0);
            while following.load(Ordering::Relaxed) {
                let mut text = String::new();
                let file = fs::File::open(entry.dir.join("progress.jsonl"));
                let _ = file.and_then(|mut f| f.seek(SeekFrom::Start(read)).and_then(|_| f.read_to_string(&mut text)));
                // The last line may not be complete yet.
                let whole = text.rfind('\n').map_or("", |end| &text[..=end]);
                read += whole.len() as u64;
                let last = whole.lines().rev().find_map(|l| serde_json::from_str::<Progress>(l).ok());
                let ended = match last {
                    Some(step @ Progress::Step { .. }) => {
                        let _ = qt.queue(move |this| this.show_progress(step));
                        false
                    }
                    Some(end) => {
                        let _ = qt.queue(move |this| this.show_progress(end));
                        true
                    }
                    None => false,
                };
                // It takes the lock a moment after its start.
                idle = if trainer(&entry.dir).is_some() { 0 } else { idle + 1 };
                if ended {
                    break;
                }
                if idle > 20 {
                    let message = i18n::tr("The training stopped unexpectedly. Start it again to continue.");
                    let _ = qt.queue(move |this| this.show_progress(Progress::Failed { message }));
                    break;
                }
                thread::sleep(Duration::from_millis(250));
            }
        });
    }

    fn show_progress(mut self: Pin<&mut Self>, progress: Progress) {
        match progress {
            Progress::Step { stage, done, total, seconds_left } => {
                let name = match stage {
                    Stage::Download => "download",
                    Stage::Train => "train",
                    Stage::Measure => "measure",
                };
                self.as_mut().set_stage(QString::from(name));
                self.as_mut().set_progress(done as f64 / total.max(1) as f64);
                self.set_minutes_left(seconds_left.map_or(-1, |s| s.div_ceil(60) as i32));
            }
            Progress::Finished => {
                // The first word is used without asking; another one never replaces the chosen word by itself.
                let first = self.chosen.is_empty().then(|| self.training.clone());
                self.as_mut().set_training(QString::default());
                match first {
                    Some(id) => self.choose(&id),
                    None => self.as_mut().set_words(QString::from(&words())),
                }
            }
            Progress::Failed { message } => {
                self.as_mut().set_training(QString::default());
                self.as_mut().set_words(QString::from(&words()));
                self.set_error(QString::from(&message));
            }
        }
    }

    fn stop_training(mut self: Pin<&mut Self>) {
        self.following.store(false, Ordering::Relaxed);
        let pid = Entry::load(&wake::dir(), &self.training.to_string()).ok().and_then(|e| trainer(&e.dir));
        if let Some(pid) = pid {
            // SAFETY: the lock proves that the process still runs.
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        self.as_mut().set_training(QString::default());
        self.set_words(QString::from(&words()));
    }

    fn pause(self: Pin<&mut Self>, paused: bool) {
        self.ask(if paused { Ask::Pause } else { Ask::Resume });
    }

    fn watch(self: Pin<&mut Self>, watching: bool, testing: bool) {
        self.ask(Ask::Watch(watching));
        self.ask(Ask::Testing(testing));
    }
}

fn recordings(entry: &Entry, with_word: bool) -> Vec<PathBuf> {
    if with_word { entry.recordings() } else { entry.others() }
}

fn to_read(entry: &Entry, with_word: bool, index: usize) -> String {
    if with_word { reading::with_word(&entry.word, index) } else { reading::without_word(&entry.word, index) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_are_files_that_others_can_read() {
        let path = env::temp_dir().join(format!("sorime-{}.wav", std::process::id()));
        save_wav(&path, &[1, -2, 3]).unwrap();
        let file = fs::read(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!((file.len(), &file[..4], &file[36..40]), (50, &b"RIFF"[..], &b"data"[..]));
        assert_eq!(vad::samples(&file[44..]).collect::<Vec<_>>(), [1, -2, 3]);
    }
}
