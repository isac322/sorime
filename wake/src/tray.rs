//! The icon that shows on the desktop whether Sorime listens.
use crate::{Command, State};
use ksni::{Handle, MenuItem, Status, ToolTip, TrayMethods, menu::StandardItem};
use sorime::i18n::tr;
use std::{
    env,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use tokio::sync::mpsc;

#[derive(Clone, Copy)]
pub enum Kind {
    Microphone,
    Keyboard,
}

pub struct Tray {
    pub state: State,
    pub message: String,
    /// During a dictation: with the red dot.
    pub lit: bool,
    /// What started the last dictation.
    pub kind: Kind,
    /// Whether the desktop shows the icon.
    pub shown: Arc<AtomicBool>,
    pub commands: mpsc::UnboundedSender<Command>,
}

impl Tray {
    /// Works without a desktop that shows it, and tells when that changes.
    pub async fn show(self) -> Result<Handle<Self>, ksni::Error> {
        self.assume_sni_available(true).spawn().await
    }

    fn ask(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn is_dictating(&self) -> bool {
        matches!(self.state, State::Dictating | State::DictatingByKey)
    }

    fn toggle(&self) -> Command {
        Command::Pause(self.state != State::Paused)
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "sorime-wake".into()
    }

    fn title(&self) -> String {
        "Sorime".into()
    }

    fn status(&self) -> Status {
        match self.state {
            State::Error | State::NoMicrophone => Status::NeedsAttention,
            _ => Status::Active,
        }
    }

    /// The icons are our own, in one style: those of some themes are hard to see on some panels. They are files,
    /// because the desktop gives only those the color of the panel. They are not in `share/icons`: Plasma looks
    /// for the icons there in a list of directories from its start, and does not find what was installed later.
    fn icon_theme_path(&self) -> String {
        let dir = env::current_exe().ok().and_then(|exe| Some(exe.parent()?.parent()?.join("share/sorime/icons")));
        dir.map(|d| d.display().to_string()).unwrap_or_default()
    }

    fn icon_name(&self) -> String {
        match self.state {
            State::Listening => "sorime-tray-microphone",
            State::Off | State::Paused | State::Error | State::NoMicrophone => "sorime-tray-microphone-off",
            State::Dictating | State::DictatingByKey | State::Finishing => match (self.kind, self.lit && self.is_dictating()) {
                (Kind::Microphone, true) => "sorime-tray-microphone-dot",
                (Kind::Microphone, false) => "sorime-tray-microphone",
                (Kind::Keyboard, true) => "sorime-tray-keyboard-dot",
                (Kind::Keyboard, false) => "sorime-tray-keyboard",
            },
        }
        .into()
    }

    fn attention_icon_name(&self) -> String {
        "dialog-warning".into()
    }

    fn tool_tip(&self) -> ToolTip {
        let description = match self.state {
            State::Listening => tr("Listening for the wake word. Click to pause."),
            State::Dictating => tr("Dictating, started with the wake word. A pause or a click ends it."),
            State::DictatingByKey => tr("Dictating, started with the shortcut. Press it again or click to stop."),
            State::Finishing => tr("The dictation has ended. Its last words are still being written."),
            State::Paused => tr("Paused. The microphone is off. Click to listen again."),
            State::Off | State::Error | State::NoMicrophone => self.message.clone(),
        };
        ToolTip { title: "Sorime".into(), description, ..ToolTip::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) {
        // Whoever clicks twice does not want to pause.
        self.ask(if self.is_dictating() || self.state == State::Finishing { Command::StopDictation } else { self.toggle() });
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let (toggle, icon) = if self.state == State::Paused { (tr("Listen again"), "media-playback-start") } else { (tr("Pause"), "media-playback-pause") };
        let item = |label: String, icon: &str, activate: fn(&mut Self, Option<String>)| -> MenuItem<Self> {
            StandardItem { label, icon_name: icon.into(), activate: Box::new(activate), ..StandardItem::default() }.into()
        };
        let mut items = vec![
            item(toggle, icon, |tray, _| tray.ask(tray.toggle())),
            item(tr("Settings…"), "configure", |tray, token| tray.ask(Command::Settings(token))),
            MenuItem::Separator,
            item(tr("Quit"), "application-exit", |tray, _| tray.ask(Command::Quit)),
        ];
        if self.is_dictating() {
            items.insert(0, item(tr("Stop dictating"), "media-playback-stop", |tray, _| tray.ask(Command::StopDictation)));
        }
        items
    }

    fn tray_available(&self) {
        self.shown.store(true, Relaxed);
        self.ask(Command::Shown);
    }

    fn tray_unavailable(&self, _reason: ksni::Error) -> bool {
        self.shown.store(false, Relaxed);
        self.ask(Command::Shown);
        true
    }
}
