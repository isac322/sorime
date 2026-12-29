//! The icon that shows on the desktop whether Sorime listens.
use crate::{Command, State};
use ksni::{Handle, MenuItem, Status, ToolTip, TrayMethods, menu::StandardItem};
use sorime::i18n::tr;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use tokio::sync::mpsc;

pub struct Tray {
    pub state: State,
    pub message: String,
    /// During a dictation: shows the red dot, not what started it.
    pub lit: bool,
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

    fn icon_name(&self) -> String {
        match self.state {
            State::Dictating | State::DictatingByKey if self.lit => "media-record",
            State::DictatingByKey => "input-keyboard",
            State::Dictating | State::Listening => "audio-input-microphone",
            State::Off | State::Paused | State::Error | State::NoMicrophone => "microphone-sensitivity-muted",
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
            State::Paused => tr("Paused. The microphone is off. Click to listen again."),
            State::Off | State::Error | State::NoMicrophone => self.message.clone(),
        };
        ToolTip { title: "Sorime".into(), description, ..ToolTip::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) {
        self.ask(if self.is_dictating() { Command::StopDictation } else { self.toggle() });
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
