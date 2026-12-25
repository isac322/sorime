//! A running recognition: a WebSocket to a provider, or the `sorime-local` process.

use crate::{
    config::Session,
    i18n::{tr, trf},
    models,
    protocol::{self, Event, Protocol},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::{fmt::Display, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::TcpStream,
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{
        self, Message,
        client::IntoClientRequest,
        http::{HeaderName, HeaderValue},
    },
};

const OPEN_LIMIT: Duration = Duration::from_secs(10);
const SETUP_LIMIT: Duration = Duration::from_secs(15);
/// The first use of a model on a graphics card compiles programs for it.
const LOAD_LIMIT: Duration = Duration::from_secs(120);
/// A frame that takes longer to hand to the kernel is stuck in a dead connection.
const SEND_LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Error {
    /// Retrying does not help.
    Refused(String),
    Lost(String),
}

impl Error {
    pub fn message(&self) -> &str {
        match self {
            Self::Refused(m) | Self::Lost(m) => m,
        }
    }
}

fn lost(e: impl Display) -> Error {
    Error::Lost(e.to_string())
}

fn refused(e: impl Display) -> Error {
    Error::Refused(e.to_string())
}

impl From<tungstenite::Error> for Error {
    fn from(e: tungstenite::Error) -> Self {
        match e {
            tungstenite::Error::Http(r) if r.status().is_client_error() && !matches!(r.status().as_u16(), 408 | 429) => {
                let body = String::from_utf8_lossy(r.body().as_deref().unwrap_or_default());
                Self::Refused(format!("{} (HTTP {})", explanation(&body), r.status().as_u16()).trim().to_owned())
            }
            e => lost(e),
        }
    }
}

/// The message in an error page. The providers use different fields. The body may still have the
/// marks of a chunked transfer around it.
fn explanation(body: &str) -> String {
    let json = body.find('{').zip(body.rfind('}')).and_then(|(a, b)| body.get(a..=b));
    let page: Value = json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
    let fields = ["/error/message", "/detail/message", "/error_message", "/err_msg", "/error", "/detail", "/message"];
    let message = fields.iter().find_map(|f| page.pointer(f)?.as_str());
    message.map_or_else(|| body.trim().chars().take(300).collect(), Into::into)
}

pub struct Socket {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    protocol: Box<dyn Protocol>,
}

pub struct Worker {
    child: Child,
    input: Option<ChildStdin>,
    lines: Lines<BufReader<ChildStdout>>,
}

pub enum Connection {
    Socket(Box<Socket>),
    Worker(Box<Worker>),
}

/// Samples per second that the model needs.
pub fn rate(session: &Session) -> u32 {
    protocol::new(session).map_or(16000, |p| p.rate())
}

impl Socket {
    async fn open(session: &Session, key: &str, protocol: Box<dyn Protocol>) -> Result<Self, Error> {
        // Fails only if it was installed before.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let wanted = protocol.request(session, key);
        let mut request = wanted.url.as_str().into_client_request().map_err(refused)?;
        for (name, value) in wanted.headers {
            let mut value = HeaderValue::from_str(&value).map_err(refused)?;
            value.set_sensitive(true);
            request.headers_mut().insert(HeaderName::from_static(name), value);
        }
        let (ws, _) = timeout(OPEN_LIMIT, connect_async(request)).await.map_err(|_| lost(tr("The service did not answer in time.")))??;
        let mut socket = Self { ws, protocol };
        let messages = socket.protocol.open();
        socket.send(messages).await?;
        Ok(socket)
    }

    async fn send(&mut self, messages: Vec<Message>) -> Result<(), Error> {
        for message in messages {
            timeout(SEND_LIMIT, self.ws.send(message)).await.map_err(|_| lost(tr("The service did not answer in time.")))??;
        }
        Ok(())
    }

    async fn next(&mut self) -> Result<Vec<Event>, Error> {
        match self.ws.next().await.ok_or_else(|| lost(tr("The connection was closed.")))?? {
            frame @ (Message::Text(_) | Message::Binary(_)) => {
                let message: Value = serde_json::from_slice(&frame.into_data()).map_err(lost)?;
                Ok(self.protocol.receive(message))
            }
            Message::Close(frame) => {
                let code = frame.as_ref().map_or(1000, |f| u16::from(f.code));
                let reason = frame.map_or(String::new(), |f| f.reason.to_string());
                match (code, self.protocol.closed()) {
                    (1000 | 1005, events) if !events.is_empty() => Ok(events),
                    // Settings or a key that the server does not accept.
                    (1007 | 1008 | 3000 | 4000..=4499, _) => Err(Error::Refused(format!("{reason} ({code})"))),
                    _ => Err(Error::Lost(format!("{} {reason} ({code})", tr("The connection was closed.")))),
                }
            }
            _ => Ok(Vec::new()),
        }
    }
}

impl Worker {
    async fn start(session: &Session) -> Result<Self, Error> {
        let job = models::Job::new(session).map_err(Error::Refused)?;
        let program = std::env::current_exe().map_err(refused)?.with_file_name("sorime-local");
        if !program.exists() {
            return Err(Error::Refused(tr("Sorime was built without local models.")));
        }
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(refused)?;
        let lines = BufReader::new(child.stdout.take().expect("stdout is piped")).lines();
        let mut input = child.stdin.take().expect("stdin is piped");
        let job = serde_json::to_string(&job).map_err(refused)? + "\n";
        input.write_all(job.as_bytes()).await.map_err(refused)?;
        Ok(Self { input: Some(input), child, lines })
    }

    async fn next(&mut self) -> Result<Vec<Event>, Error> {
        let Some(line) = self.lines.next_line().await.map_err(lost)? else {
            return Err(Error::Refused(tr("The local model stopped unexpectedly.")));
        };
        let text = line.get(1..).unwrap_or_default().to_owned();
        Ok(vec![match line.as_bytes().first() {
            Some(b'R') => Event::Ready,
            Some(b'P') => Event::Interim(text),
            Some(b'C') => Event::Final(text),
            Some(b'D') => Event::Done,
            _ => Event::Refused(text),
        }])
    }
}

impl Connection {
    /// Returns when the server or model is ready for audio.
    pub async fn open(session: &Session, key: &str) -> Result<Self, Error> {
        let (mut connection, limit) = match protocol::new(session) {
            Some(protocol) => {
                let ready = protocol.ready_when_open();
                let connection = Self::Socket(Box::new(Socket::open(session, key, protocol).await?));
                if ready {
                    return Ok(connection);
                }
                (connection, SETUP_LIMIT)
            }
            None => (Self::Worker(Box::new(Worker::start(session).await?)), LOAD_LIMIT),
        };
        let ready = async {
            loop {
                for event in connection.next().await? {
                    match event {
                        Event::Ready => return Ok(()),
                        Event::Send(message) => connection.answer(message).await?,
                        Event::Refused(m) => return Err(Error::Refused(m)),
                        // Before the start it is about the settings.
                        Event::Lost(m) => return Err(Error::Lost(m)),
                        _ => {}
                    }
                }
            }
        };
        timeout(limit, ready).await.map_err(|_| lost(tr("The service did not answer in time.")))??;
        Ok(connection)
    }

    pub async fn audio(&mut self, data: &[u8]) -> Result<(), Error> {
        match self {
            Self::Socket(s) => {
                let messages = s.protocol.audio(data);
                s.send(messages).await
            }
            Self::Worker(w) => match &mut w.input {
                Some(input) => input.write_all(data).await.map_err(lost),
                None => Ok(()),
            },
        }
    }

    /// There is no more audio.
    pub async fn finish(&mut self) -> Result<(), Error> {
        match self {
            Self::Socket(s) => {
                let messages = s.protocol.finish();
                s.send(messages).await
            }
            Self::Worker(w) => {
                w.input = None;
                Ok(())
            }
        }
    }

    /// Can be cancelled without losing an event.
    pub async fn next(&mut self) -> Result<Vec<Event>, Error> {
        match self {
            Self::Socket(s) => s.next().await,
            Self::Worker(w) => w.next().await,
        }
    }

    pub async fn answer(&mut self, message: Message) -> Result<(), Error> {
        match self {
            Self::Socket(s) => s.send(vec![message]).await,
            Self::Worker(_) => Ok(()),
        }
    }

    /// Whether the other side has to answer pings to count as alive.
    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Socket(_))
    }

    pub fn lifetime(&self) -> Duration {
        match self {
            Self::Socket(s) => s.protocol.lifetime(),
            Self::Worker(_) => Duration::MAX,
        }
    }

    pub fn reports_end(&self) -> bool {
        match self {
            Self::Socket(s) => s.protocol.reports_end(),
            Self::Worker(_) => true,
        }
    }

    /// A normal close: the server sees that nothing went wrong.
    pub async fn close(self) {
        match self {
            Self::Socket(mut s) => {
                let _ = timeout(Duration::from_secs(1), async {
                    s.ws.close(None).await?;
                    while let Some(Ok(_)) = s.ws.next().await {}
                    Ok::<_, tungstenite::Error>(())
                })
                .await;
            }
            Self::Worker(mut w) => {
                w.input = None;
                let _ = w.child.kill().await;
            }
        }
    }
}

/// Tries the settings without audio.
pub async fn check(session: &Session, key: &str) -> Result<(), String> {
    let connection = Connection::open(session, key).await.map_err(|e| e.message().to_owned())?;
    connection.close().await;
    Ok(())
}

/// Message for a connection that could not be made.
pub fn failure(session: &Session, message: &str) -> String {
    format!("{}: {message}", trf("Could not connect to {}", tr(session.provider.name)))
}

#[cfg(test)]
mod tests {
    use super::explanation;

    #[test]
    fn error_pages() {
        assert_eq!(explanation("8a\r\n{\"code\":\"x\",\"error\":\"Bad key\"}\r\n0\r\n"), "Bad key");
        assert_eq!(explanation("{\"error\":{\"message\":\"Bad key\"}}"), "Bad key");
        assert_eq!(explanation(" Not found "), "Not found");
    }
}
