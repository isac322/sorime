//! The window's side of `sorime-wake`, which listens for the wake word.
use futures_util::StreamExt;
use sorime::{config, wake};
use std::{
    fs, io,
    path::Path,
    process::{Command as Process, Stdio},
    thread,
};
use tokio::sync::mpsc;
use zbus::{Connection, fdo::DBusProxy, names::BusName};

#[zbus::proxy(
    interface = "io.github.isac322.Sorime.Wake",
    default_service = "io.github.isac322.Sorime.Wake",
    default_path = "/io/github/isac322/Sorime/Wake"
)]
trait Wake {
    fn pause(&self) -> zbus::Result<()>;
    fn resume(&self) -> zbus::Result<()>;
    fn reload(&self) -> zbus::Result<()>;
    fn quit(&self) -> zbus::Result<()>;
    fn watch(&self) -> zbus::Result<()>;
    fn unwatch(&self) -> zbus::Result<()>;
    fn set_testing(&self, testing: bool) -> zbus::Result<()>;
    #[zbus(property)]
    fn state(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn message(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn level(&self) -> zbus::Result<f64>;
    #[zbus(property)]
    fn score(&self) -> zbus::Result<f64>;
    #[zbus(signal)]
    fn heard(&self, accepted: bool, score: f64, margin: f64) -> zbus::Result<()>;
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Pause,
    Resume,
    Reload,
    Quit,
    Watch(bool),
    Testing(bool),
}

pub enum State {
    Is { state: String, message: String },
    Level { level: f64, score: f64 },
    Heard(bool),
}

pub struct Handle(mpsc::UnboundedSender<Command>);

impl Handle {
    pub fn ask(&self, command: Command) {
        let _ = self.0.send(command);
    }
}

/// Reports what the listener does until the window is closed.
pub fn connect(show: impl Fn(State) + Send + 'static) -> Handle {
    let (sender, commands) = mpsc::unbounded_channel();
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
        if let Err(e) = runtime.map_err(zbus::Error::from).and_then(|r| r.block_on(follow(commands, show))) {
            eprintln!("no connection to sorime-wake: {e}");
        }
    });
    Handle(sender)
}

async fn follow(mut commands: mpsc::UnboundedReceiver<Command>, show: impl Fn(State)) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let wake = WakeProxy::new(&bus).await?;
    let mut owners = wake.inner().receive_owner_changed().await?;
    let mut states = wake.receive_state_changed().await;
    let mut messages = wake.receive_message_changed().await;
    let mut levels = wake.receive_level_changed().await;
    let mut heard = wake.receive_heard().await?;
    let names = DBusProxy::new(&bus).await?;
    let mut running = names.name_has_owner(BusName::try_from(wake::BUS_NAME)?).await?;
    let (mut watching, mut testing) = (false, false);
    let mut changed = true;
    loop {
        if std::mem::take(&mut changed) {
            let state = if running { wake.state().await.unwrap_or_default() } else { "off".into() };
            let message = if running { wake.message().await.unwrap_or_default() } else { String::new() };
            show(State::Is { state, message });
        }
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else { return Ok(()) };
                match command {
                    Command::Watch(on) => watching = on,
                    Command::Testing(on) => testing = on,
                    _ => {}
                }
                if running && let Err(e) = send(&wake, command).await {
                    eprintln!("sorime-wake: {e}");
                }
            }
            Some(owner) = owners.next() => {
                running = owner.is_some();
                changed = true;
                // A restarted listener does not know what the old one was asked for.
                if running {
                    for command in [Command::Watch(watching), Command::Testing(testing)] {
                        let _ = send(&wake, command).await;
                    }
                }
            }
            Some(_) = states.next() => changed = true,
            Some(_) = messages.next() => changed = true,
            Some(level) = levels.next() => {
                let level = level.get().await.unwrap_or_default();
                show(State::Level { level, score: wake.score().await.unwrap_or_default() });
            }
            Some(signal) = heard.next() => {
                if let Ok(args) = signal.args() {
                    show(State::Heard(args.accepted));
                }
            }
        }
    }
}

async fn send(wake: &WakeProxy<'_>, command: Command) -> zbus::Result<()> {
    match command {
        Command::Pause => wake.pause().await,
        Command::Resume => wake.resume().await,
        Command::Reload => wake.reload().await,
        Command::Quit => wake.quit().await,
        Command::Watch(true) => wake.watch().await,
        Command::Watch(false) => wake.unwatch().await,
        Command::Testing(testing) => wake.set_testing(testing).await,
    }
}

/// Starts the listener now and at every login, or only undoes the latter.
pub fn autostart(on: bool, program: &Path) -> io::Result<()> {
    let file = config::path().with_file_name("autostart").join("sorime-wake.desktop");
    if !on {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(file.parent().expect("a file is in a directory"))?;
    let exec = program.display().to_string().replace('\\', r"\\").replace('"', r#"\""#);
    let entry = format!("[Desktop Entry]\nType=Application\nName=Sorime\nIcon=audio-input-microphone\nExec=\"{exec}\"\nX-KDE-autostart-phase=2\n");
    fs::write(file, entry)?;
    // A second one ends by itself.
    let mut child = Process::new(program).stdin(Stdio::null()).spawn()?;
    thread::spawn(move || child.wait());
    Ok(())
}
