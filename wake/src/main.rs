//! Listens for the wake word on this computer, and starts a dictation with what is said after it.
//!
//! There is one for each session, in the mode `Wake`. It starts `sorime --stdin` for each
//! dictation, so that everything after the microphone is the same as with the shortcut.
mod bus;
mod dictation;
mod microphone;
mod picture;
mod tray;

use bus::Bus;
use dictation::{Dictation, Phase};
use microphone::Microphone;
use picture::Kind;
use sorime::{
    config::{self, Config, Mode},
    i18n::{self, tr, trf},
    wake::{self, Entry},
};
use sorime_wake::{CHUNK, Listener};
use std::{
    env, io,
    path::PathBuf,
    process::{ExitCode, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::mpsc,
    time::{Instant, sleep_until},
};
use tray::Tray;

/// A microphone that sends nothing for this long is gone. A busy computer can be late.
const NO_SOUND: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(2);
/// How long the icon shows each of its two pictures during a dictation.
const BLINK_MS: u128 = 700;
/// In the other mode it ends when nobody has asked for anything this long.
const UNUSED: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq)]
enum State {
    Off,
    Listening,
    Paused,
    /// After the wake word.
    Dictating,
    /// Started by the shortcut. Only the shortcut ends it.
    DictatingByKey,
    /// The microphone does not record for a dictation any more, and its last text is on its way.
    Finishing,
    NoMicrophone,
    Error,
}

impl State {
    /// On the bus.
    fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Listening => "listening",
            Self::Paused => "paused",
            Self::Dictating => "dictating",
            Self::DictatingByKey => "dictating_by_key",
            Self::Finishing => "finishing",
            Self::NoMicrophone => "no_microphone",
            Self::Error => "error",
        }
    }
}

enum Command {
    Pause(bool),
    /// Ends the dictation, and listens again.
    StopDictation,
    Reload,
    Quit,
    /// With a token for the focus.
    Settings(Option<String>),
    /// The desktop shows the icon, or no longer does.
    Shown,
    /// By the program with this name on the bus.
    Watch(String, bool),
    Test(String, bool),
    Gone(String),
}

enum Event {
    Command(Command),
    Sound(Option<Box<[i16; CHUNK]>>),
    DictationEnded,
    Time,
}

fn sibling(program: &str) -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(program))
}

/// From 60 dB below the loudest sound to the loudest.
fn level(sound: &[i16]) -> f32 {
    let peak = sound.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    (1.0 + (f32::from(peak) / 32768.0).log10() / 3.0).clamp(0.0, 1.0)
}

struct Program {
    commands: mpsc::UnboundedSender<Command>,
    bus: Bus,
    tray: Option<ksni::Handle<Tray>>,
    config: Config,
    /// The word that is loaded.
    word: Option<Entry>,
    listener: Option<Listener>,
    /// Why it cannot listen until the settings change.
    problem: Option<String>,
    /// The desktop shows the icon.
    shown: Arc<AtomicBool>,
    /// What the icon and the bus show.
    showing: (State, String),
    /// Since when it shows this state.
    since: Instant,
    lit: bool,
    /// What started the last dictation.
    kind: Kind,
    paused: bool,
    microphone: Option<Microphone>,
    /// Sound does arrive.
    alive: bool,
    /// When the last sound came, or when the recording started or ended.
    last_sound: Instant,
    dictation: Option<Dictation>,
    /// A dictation runs that the wake word did not start.
    other_dictation: Option<Phase>,
    /// The dictation after the wake word has stopped by itself or by the shortcut.
    ending: bool,
    unused_since: Instant,
}

impl Program {
    fn is_wanted(&self) -> bool {
        self.config.mode == Some(Mode::Wake) || self.bus.is_tested()
    }

    /// Nobody may be listened to without seeing it. Whoever tests sees it in the window.
    fn may_listen(&self) -> bool {
        self.is_wanted() && !self.paused && self.problem.is_none() && (self.shown.load(Relaxed) || self.bus.is_tested())
    }

    fn state(&self) -> (State, String) {
        if !self.is_wanted() {
            (State::Off, self.problem.clone().unwrap_or_default())
        } else if self.paused {
            (State::Paused, String::new())
        } else if let Some(problem) = &self.problem {
            (State::Error, problem.clone())
        } else if !self.may_listen() {
            (State::Error, tr("The desktop has no system tray that shows when Sorime listens. So it does not listen."))
        } else if let Some(dictation) = &self.dictation {
            let finishing = dictation.is_finishing() || self.ending;
            (if finishing { State::Finishing } else { State::Dictating }, String::new())
        } else if let Some(phase) = self.other_dictation {
            (if phase == Phase::Finishing { State::Finishing } else { State::DictatingByKey }, String::new())
        } else if !self.alive {
            (State::NoMicrophone, tr("The microphone is not available. Sorime listens again as soon as it is back."))
        } else {
            (State::Listening, String::new())
        }
    }

    fn load_word(&mut self) -> Result<(), String> {
        let id = &self.config.wake.word;
        if id.is_empty() {
            return Err(tr("No wake word is chosen. Choose one in Sorime Settings."));
        }
        let word = Entry::load(&wake::dir(), id).map_err(|e| trf("Could not read the wake word: {}", e))?;
        if self.listener.is_some() && self.word.as_ref() == Some(&word) {
            return Ok(());
        }
        let listener = Listener::open(&word).map_err(|e| trf("Could not load the wake word: {}", e))?;
        self.listener = Some(listener.ok_or_else(|| tr("The wake word is not trained yet. Train it in Sorime Settings."))?);
        self.word = Some(word);
        Ok(())
    }

    fn reload(&mut self) {
        let source = self.config.source.clone();
        let config = Config::load(&config::path());
        self.problem = config.map(|c| self.config = c).err();
        if source != self.config.source {
            self.microphone = None;
        }
        if self.problem.is_none() && self.is_wanted() {
            self.problem = self.load_word().err();
        }
    }

    /// Makes the recording, the icon and the bus agree with everything else.
    async fn update(&mut self) {
        self.update_tray().await;
        if !self.may_listen() {
            self.stop_listening();
            self.other_dictation = None;
            self.alive = true;
        } else if self.microphone.is_none() && (self.alive || self.last_sound.elapsed() >= RETRY) {
            match Microphone::start(self.config.source.as_deref()) {
                Ok(microphone) => self.microphone = Some(microphone),
                Err(e) => self.problem = Some(trf("Could not run pw-record: {}", e)),
            }
            self.last_sound = Instant::now();
        }
        let now = self.state();
        let changed = now != self.showing;
        match now.0 {
            State::Dictating => self.kind = Kind::Microphone,
            State::DictatingByKey => self.kind = Kind::Keyboard,
            _ => {}
        }
        if changed {
            self.showing = now;
            self.since = Instant::now();
        }
        let (state, message) = &self.showing;
        // The sound of the microphone comes often enough to need no other clock.
        let blinks = self.config.blink && matches!(state, State::Dictating | State::DictatingByKey);
        let lit = !blinks || (self.since.elapsed().as_millis() / BLINK_MS).is_multiple_of(2);
        if changed || lit != self.lit {
            self.lit = lit;
            if let Some(tray) = &self.tray {
                tray.update(|t| (t.state, t.message, t.lit, t.kind) = (*state, message.clone(), lit, self.kind)).await;
            }
        }
        if changed {
            self.bus.show(*state, message).await;
        }
        if self.is_wanted() || self.bus.is_watched() {
            self.unused_since = Instant::now();
        }
    }

    /// The icon is there as long as it may listen or could be asked to.
    async fn update_tray(&mut self) {
        if !self.is_wanted() {
            if let Some(tray) = self.tray.take() {
                tray.shutdown().await;
                self.shown.store(false, Relaxed);
            }
        } else if self.tray.is_none() {
            let (state, message) = self.showing.clone();
            let tray = Tray { state, message, lit: self.lit, kind: self.kind, shown: self.shown.clone(), commands: self.commands.clone() };
            self.shown.store(true, Relaxed);
            match tray.show().await {
                Ok(tray) => self.tray = Some(tray),
                Err(e) => {
                    self.shown.store(false, Relaxed);
                    self.problem = Some(e.to_string());
                }
            }
        }
    }

    fn stop_listening(&mut self) {
        self.microphone = None;
        if let Some(listener) = &mut self.listener {
            listener.reset();
        }
        if let Some(dictation) = &mut self.dictation {
            dictation.finish();
        }
    }

    fn stop_dictation(&mut self) {
        match &mut self.dictation {
            Some(dictation) => dictation.finish(),
            None => {
                dictation::stop_running();
                self.other_dictation = self.other_dictation.map(|_| Phase::Finishing);
            }
        }
    }

    /// When something has to happen without any other event.
    fn next_time(&self) -> Instant {
        if !self.is_wanted() {
            self.unused_since + UNUSED
        } else if self.may_listen() && self.microphone.is_none() {
            self.last_sound + RETRY
        } else if self.may_listen() && self.alive {
            self.last_sound + NO_SOUND
        } else {
            Instant::now() + Duration::from_secs(3600)
        }
    }

    async fn hear(&mut self, sound: &[i16; CHUNK]) {
        self.last_sound = Instant::now();
        self.alive = true;
        if let Some(dictation) = &mut self.dictation {
            dictation.hear(sound);
            self.ending = dictation::phase() == Some(Phase::Finishing);
        } else if let Some(listener) = &mut self.listener {
            let other = dictation::phase();
            if other.is_some() && self.other_dictation.is_none() {
                listener.reset();
            }
            self.other_dictation = other;
            if other.is_none() {
                let heard = listener.feed(sound);
                match heard {
                    Ok(Some(rest)) => self.react(&rest).await,
                    Ok(None) => {}
                    Err(e) => self.problem = Some(e),
                }
            }
        }
        if self.bus.is_watched() {
            self.bus.show_level(level(sound)).await;
        }
    }

    /// `sound` is what was said after the wake word until now.
    async fn react(&mut self, sound: &[i16]) {
        self.bus.heard().await;
        if self.bus.is_tested() {
            return;
        }
        if let Some(listener) = &mut self.listener {
            listener.reset();
        }
        match sibling("sorime").and_then(|program| Dictation::start(&program, self.config.wake.silence_ms, sound)) {
            Ok(dictation) => (self.dictation, self.ending) = (Some(dictation), false),
            Err(e) => self.problem = Some(trf("Could not start the dictation: {}", e)),
        }
    }

    /// The microphone was unplugged, or the sound server ended.
    fn lose_microphone(&mut self) {
        self.stop_listening();
        self.alive = false;
        self.last_sound = Instant::now();
    }

    fn open_settings(&mut self, token: Option<String>) {
        let open = |program: PathBuf| {
            let mut settings = tokio::process::Command::new(program);
            if let Some(token) = token {
                settings.env("XDG_ACTIVATION_TOKEN", token);
            }
            settings.stdin(Stdio::null()).spawn()
        };
        if let Err(e) = sibling("sorime-settings").and_then(open) {
            eprintln!("cannot open the settings: {e}");
        }
    }

    /// Returns whether to go on.
    async fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Command(Command::Quit) => return false,
            Event::Command(Command::StopDictation) => self.stop_dictation(),
            Event::Command(Command::Pause(paused)) => {
                self.paused = paused;
                // It would show that the microphone is off.
                if paused {
                    self.stop_dictation();
                }
                if !paused && self.problem.is_some() {
                    self.reload();
                }
            }
            Event::Command(Command::Reload) => self.reload(),
            Event::Command(Command::Settings(token)) => self.open_settings(token),
            Event::Command(Command::Shown) => {}
            Event::Command(Command::Watch(name, on)) => self.bus.watch(name, on),
            Event::Command(Command::Test(name, on)) => {
                self.bus.test(name, on);
                if on {
                    self.reload();
                }
            }
            Event::Command(Command::Gone(name)) => self.bus.forget(&name),
            Event::Sound(Some(sound)) => self.hear(&sound).await,
            Event::Sound(None) => self.lose_microphone(),
            Event::DictationEnded => self.dictation = None,
            Event::Time if !self.is_wanted() => return self.bus.is_watched() || self.unused_since.elapsed() < UNUSED,
            Event::Time if self.microphone.is_some() && self.alive => {
                // The recorder still runs, and goes on when the microphone is back.
                let microphone = self.microphone.take();
                self.lose_microphone();
                self.microphone = microphone;
            }
            Event::Time => {}
        }
        true
    }

    async fn next(&mut self, commands: &mut mpsc::UnboundedReceiver<Command>) -> Event {
        let time = self.next_time();
        let sound = async {
            match &mut self.microphone {
                Some(microphone) => microphone.next().await,
                None => std::future::pending().await,
            }
        };
        let ended = async {
            match &mut self.dictation {
                Some(dictation) => dictation.ended().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            Some(command) = commands.recv() => Event::Command(command),
            sound = sound => Event::Sound(sound),
            () = ended => Event::DictationEnded,
            () = sleep_until(time) => Event::Time,
        }
    }
}

async fn run() -> Result<(), String> {
    let error = |e: io::Error| e.to_string();
    let (mut term, mut int) = (signal(SignalKind::terminate()).map_err(error)?, signal(SignalKind::interrupt()).map_err(error)?);
    let (sender, mut commands) = mpsc::unbounded_channel();
    let Some(bus) = Bus::connect(sender.clone()).await.map_err(|e| e.to_string())? else { return Ok(()) };
    let mut program = Program {
        commands: sender,
        bus,
        tray: None,
        config: Config::default(),
        word: None,
        listener: None,
        problem: None,
        shown: Arc::new(AtomicBool::new(false)),
        showing: (State::Off, String::new()),
        since: Instant::now(),
        lit: true,
        kind: Kind::Microphone,
        paused: false,
        microphone: None,
        alive: true,
        last_sound: Instant::now(),
        dictation: None,
        other_dictation: None,
        ending: false,
        unused_since: Instant::now(),
    };
    program.reload();
    program.update().await;
    loop {
        let event = tokio::select! {
            event = program.next(&mut commands) => event,
            _ = term.recv() => break,
            _ = int.recv() => break,
        };
        if !program.handle(event).await {
            break;
        }
        program.update().await;
    }
    program.stop_listening();
    if let Some(tray) = program.tray.take() {
        tray.shutdown().await;
    }
    if let Some(dictation) = program.dictation.take() {
        dictation.hand_over().await;
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    i18n::init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
