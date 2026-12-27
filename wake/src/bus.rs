//! What the settings window sees of `sorime-wake`, on the session bus.
use crate::{Command, State};
use futures_util::StreamExt;
use sorime::wake::{BUS_NAME, BUS_PATH};
use std::{collections::HashMap, io};
use tokio::{sync::mpsc, task::JoinHandle};
use zbus::{
    Connection, MessageStream,
    fdo::{DBusProxy, RequestNameFlags, RequestNameReply},
    interface,
    message::Header,
    names::BusName,
    object_server::{InterfaceRef, SignalEmitter},
};

pub struct Service {
    state: State,
    word: String,
    message: String,
    level: f64,
    score: f64,
    commands: mpsc::UnboundedSender<Command>,
}

impl Service {
    fn ask(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

fn sender(header: &Header<'_>) -> String {
    header.sender().map(ToString::to_string).unwrap_or_default()
}

// The name is `wake::BUS_NAME`.
#[interface(name = "io.github.isac322.Sorime.Wake")]
impl Service {
    fn pause(&self) {
        self.ask(Command::Pause(true));
    }

    fn resume(&self) {
        self.ask(Command::Pause(false));
    }

    fn reload(&self) {
        self.ask(Command::Reload);
    }

    fn quit(&self) {
        self.ask(Command::Quit);
    }

    /// Asks for `Level` and `Score` until `Unwatch` or the end of the caller.
    fn watch(&self, #[zbus(header)] header: Header<'_>) {
        self.ask(Command::Watch(sender(&header), true));
    }

    fn unwatch(&self, #[zbus(header)] header: Header<'_>) {
        self.ask(Command::Watch(sender(&header), false));
    }

    /// While somebody tests, it listens in every mode, and the wake word only sends `Heard`.
    fn set_testing(&self, testing: bool, #[zbus(header)] header: Header<'_>) {
        self.ask(Command::Test(sender(&header), testing));
    }

    #[zbus(property)]
    fn state(&self) -> &str {
        self.state.name()
    }

    /// Id of the word.
    #[zbus(property)]
    fn word(&self) -> &str {
        &self.word
    }

    /// Why it does not listen, for the user.
    #[zbus(property)]
    fn message(&self) -> &str {
        &self.message
    }

    /// Loudness: 0 is 60 dB below the loudest sound, and 1 is the loudest.
    #[zbus(property)]
    fn level(&self) -> f64 {
        self.level
    }

    #[zbus(property)]
    fn score(&self) -> f64 {
        self.score
    }

    /// `margin` is not a number if there is no second look.
    #[zbus(signal)]
    async fn heard(emitter: &SignalEmitter<'_>, accepted: bool, score: f64, margin: f64) -> zbus::Result<()>;
}

/// What a program on the bus asked for.
#[derive(Default)]
struct Client {
    watches: bool,
    tests: bool,
    /// Waits for its end.
    end: Option<JoinHandle<()>>,
}

pub struct Bus {
    connection: Connection,
    service: InterfaceRef<Service>,
    clients: HashMap<String, Client>,
    commands: mpsc::UnboundedSender<Command>,
}

impl Bus {
    /// None if another one runs already.
    pub async fn connect(commands: mpsc::UnboundedSender<Command>) -> zbus::Result<Option<Self>> {
        let connection = Connection::session().await?;
        let service = Service { state: State::Off, word: String::new(), message: String::new(), level: 0.0, score: 0.0, commands: commands.clone() };
        connection.object_server().at(BUS_PATH, service).await?;
        let reply = connection.request_name_with_flags(BUS_NAME, RequestNameFlags::DO_NOT_QUEUE).await;
        match reply {
            Ok(RequestNameReply::PrimaryOwner) => {}
            Ok(_) | Err(zbus::Error::NameTaken) => return Ok(None),
            Err(e) => return Err(e),
        }
        let service = connection.object_server().interface(BUS_PATH).await?;
        // The bus ends with the session, and nothing could show or stop the listening after it.
        let (mut messages, end) = (MessageStream::from(&connection), commands.clone());
        tokio::spawn(async move {
            while let Some(Ok(_)) = messages.next().await {}
            let _ = end.send(Command::Quit);
        });
        Ok(Some(Self { connection, service, clients: HashMap::new(), commands }))
    }

    pub async fn show(&self, state: State, word: &str, message: &str) {
        let mut service = self.service.get_mut().await;
        let emitter = self.service.signal_emitter();
        if service.word != word {
            word.clone_into(&mut service.word);
            let _ = service.word_changed(emitter).await;
        }
        if service.message != message {
            message.clone_into(&mut service.message);
            let _ = service.message_changed(emitter).await;
        }
        if service.state != state {
            service.state = state;
            let _ = service.state_changed(emitter).await;
        }
    }

    pub async fn show_sound(&self, level: f32, score: f32) {
        let mut service = self.service.get_mut().await;
        (service.level, service.score) = (level.into(), score.into());
        let emitter = self.service.signal_emitter();
        let _ = service.score_changed(emitter).await;
        let _ = service.level_changed(emitter).await;
    }

    pub async fn heard(&self, accepted: bool, score: f32, margin: Option<f32>) {
        let _ = Service::heard(self.service.signal_emitter(), accepted, score.into(), margin.map_or(f64::NAN, f64::from)).await;
    }

    pub fn watch(&mut self, name: String, on: bool) {
        self.change(name, |client| client.watches = on);
    }

    pub fn test(&mut self, name: String, on: bool) {
        self.change(name, |client| client.tests = on);
    }

    pub fn is_watched(&self) -> bool {
        self.clients.values().any(|c| c.watches)
    }

    pub fn is_tested(&self) -> bool {
        self.clients.values().any(|c| c.tests)
    }

    pub fn forget(&mut self, name: &str) {
        if let Some(Client { end: Some(end), .. }) = self.clients.remove(name) {
            end.abort();
        }
    }

    fn change(&mut self, name: String, set: impl FnOnce(&mut Client)) {
        let client = self.clients.entry(name.clone()).or_default();
        set(client);
        if !client.watches && !client.tests {
            self.forget(&name);
        } else if client.end.is_none() {
            let (connection, commands) = (self.connection.clone(), self.commands.clone());
            client.end = Some(tokio::spawn(async move {
                if let Err(e) = gone(&connection, &name).await {
                    eprintln!("cannot watch {name}: {e}");
                }
                let _ = commands.send(Command::Gone(name));
            }));
        }
    }
}

/// Returns when the program with this name has left the bus.
async fn gone(connection: &Connection, name: &str) -> zbus::Result<()> {
    let bus = DBusProxy::new(connection).await?;
    let mut changes = bus.receive_name_owner_changed_with_args(&[(0, name)]).await?;
    if bus.name_has_owner(BusName::try_from(name)?).await? {
        changes.next().await.ok_or_else(|| io::Error::from(io::ErrorKind::ConnectionReset))?;
    }
    Ok(())
}
