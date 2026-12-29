//! The connection to `sorime-proxy`. No final text is lost when the proxy restarts.

use crate::{i18n::tr, text};
use std::{collections::VecDeque, path::PathBuf, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    sync::mpsc,
    time::{sleep, timeout},
};

/// How long the proxy may take to return text at the end.
const RETURN_LIMIT: Duration = Duration::from_secs(5);

pub enum Text {
    /// Replaces the interim text before it.
    Interim(String),
    Final(String),
}

impl Text {
    /// A line for the proxy.
    fn line(&self) -> String {
        let (kind, text) = match self {
            Self::Interim(text) => ('P', text),
            Self::Final(text) => ('C', text),
        };
        format!("{kind}{}\n", text::line(text))
    }
}

/// Waits a moment, because KWin restarts the proxy after a crash.
pub async fn connect(path: &PathBuf) -> Result<UnixStream, String> {
    for _ in 0..30 {
        if let Ok(stream) = UnixStream::connect(path).await {
            return Ok(stream);
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err(tr("Dictation is not connected to KWin. Open Sorime Settings to connect it."))
}

pub struct Delivery {
    path: PathBuf,
    stream: UnixStream,
    /// Final texts that are not in a text field yet, as lines.
    open: VecDeque<String>,
    interim: Option<String>,
    /// Read from the proxy. Complete lines are removed.
    answers: Vec<u8>,
    /// The proxy acknowledges final texts. One of an older version does not.
    acknowledges: bool,
    /// The request for acknowledgements was answered on this connection.
    answered: bool,
    /// How many of the open texts were written to this connection.
    written: usize,
}

impl Delivery {
    pub fn new(path: PathBuf, stream: UnixStream) -> Self {
        Self { path, stream, open: VecDeque::new(), interim: None, answers: Vec::new(), acknowledges: false, answered: false, written: 0 }
    }

    /// Delivers texts until the sender is gone, also to a restarted proxy. Returns the text that
    /// found no text field, and an error if the proxy is gone.
    pub async fn run(mut self, mut texts: mpsc::UnboundedReceiver<Text>) -> (String, Result<(), String>) {
        let mut buffer = [0; 1024];
        let mut alive = self.stream.write_all(b"A\n").await.is_ok();
        loop {
            while !alive {
                if self.answers == b"busy" {
                    return (self.undelivered(), Err(tr("Another program is dictating.")));
                }
                sleep(Duration::from_millis(200)).await;
                self.stream = match connect(&self.path).await {
                    Ok(stream) => stream,
                    Err(e) => {
                        texts.close();
                        while let Some(text) = texts.recv().await {
                            self.remember(&text);
                        }
                        return (self.undelivered(), Err(e));
                    }
                };
                self.answers.clear();
                self.answered = false;
                if !self.acknowledges {
                    // An older version has entered what it got, and never said so.
                    self.open.drain(..self.written);
                }
                self.written = 0;
                let again: String = ["A\n"].into_iter().chain(self.open.iter().map(String::as_str)).chain(self.interim.as_deref()).collect();
                alive = self.stream.write_all(again.as_bytes()).await.is_ok();
                if alive {
                    self.written = self.open.len();
                }
            }
            alive = tokio::select! {
                text = texts.recv() => match text {
                    Some(text) => {
                        self.remember(&text);
                        let written = self.stream.write_all(text.line().as_bytes()).await.is_ok();
                        if written {
                            self.written = self.open.len();
                        }
                        written
                    }
                    None => {
                        let _ = self.stream.shutdown().await;
                        let _ = timeout(RETURN_LIMIT, self.stream.read_to_end(&mut self.answers)).await;
                        self.read_answers();
                        if !self.answers.is_empty() {
                            return (String::from_utf8_lossy(&self.answers).into_owned(), Ok(()));
                        }
                        if !self.acknowledges || self.open.is_empty() {
                            return (String::new(), Ok(()));
                        }
                        // It crashed with text that nobody has seen.
                        false
                    }
                },
                read = self.stream.read(&mut buffer) => {
                    let n = read.unwrap_or(0);
                    self.answers.extend_from_slice(&buffer[..n]);
                    self.read_answers();
                    n > 0
                }
            };
        }
    }

    fn remember(&mut self, text: &Text) {
        match text {
            Text::Interim(_) => self.interim = Some(text.line()),
            Text::Final(_) => {
                self.interim = None;
                self.open.push_back(text.line());
            }
        }
    }

    fn read_answers(&mut self) {
        while self.answers.starts_with(b"A\n") {
            self.answers.drain(..2);
            self.acknowledges = true;
            // The first one answers the request itself.
            if std::mem::replace(&mut self.answered, true) {
                self.open.pop_front();
            }
        }
    }

    fn undelivered(&self) -> String {
        text::join(self.open.iter().chain(&self.interim).map(|line| &line[1..]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncBufReadExt, BufReader},
        net::UnixListener,
    };

    /// The file of a socket, which stays when its listener is gone.
    struct SocketFile(PathBuf);

    impl Drop for SocketFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    struct Proxy {
        listener: UnixListener,
        file: SocketFile,
        texts: mpsc::UnboundedSender<Text>,
        delivery: tokio::task::JoinHandle<(String, Result<(), String>)>,
    }

    async fn proxy(name: &str) -> Proxy {
        let path = std::env::temp_dir().join(format!("sorime-{name}-{}", std::process::id()));
        let listener = UnixListener::bind(&path).unwrap();
        let file = SocketFile(path.clone());
        let (texts, receiver) = mpsc::unbounded_channel();
        let stream = connect(&path).await.unwrap();
        Proxy { listener, file, delivery: tokio::spawn(Delivery::new(path, stream).run(receiver)), texts }
    }

    impl Proxy {
        async fn accept(&self) -> BufReader<UnixStream> {
            BufReader::new(self.listener.accept().await.unwrap().0)
        }

        fn say(&self, text: &str) {
            self.texts.send(Text::Final(text.into())).unwrap();
        }
    }

    async fn expect(stream: &mut BufReader<UnixStream>, lines: &[&str]) {
        for expected in lines {
            let mut line = String::new();
            timeout(Duration::from_secs(5), stream.read_line(&mut line)).await.unwrap().unwrap();
            assert_eq!(line.trim_end(), *expected);
        }
    }

    #[tokio::test]
    async fn inv11_a_restarted_proxy_gets_only_what_was_not_delivered() {
        let p = proxy("restart").await;
        let mut first = p.accept().await;
        p.say("one");
        p.say("two");
        p.texts.send(Text::Interim("three".into())).unwrap();
        expect(&mut first, &["A", "Cone", "Ctwo", "Pthree"]).await;
        first.write_all(b"A\nA\n").await.unwrap();
        drop(first);
        let mut second = p.accept().await;
        expect(&mut second, &["A", "Ctwo", "Pthree"]).await;
        // Only the request is answered, not the text.
        second.write_all(b"A\n").await.unwrap();
        drop(second);
        let mut third = p.accept().await;
        expect(&mut third, &["A", "Ctwo", "Pthree"]).await;
        third.write_all(b"A\nA\n").await.unwrap();
        drop(p.texts);
        expect(&mut third, &[""]).await;
        drop(third);
        assert_eq!(p.delivery.await.unwrap(), (String::new(), Ok(())));
    }

    #[tokio::test]
    async fn inv11_text_entered_by_an_older_version_is_not_repeated() {
        let p = proxy("replaced").await;
        let mut old = p.accept().await;
        p.say("eins");
        expect(&mut old, &["A", "Ceins"]).await;
        drop(old);
        let mut new = p.accept().await;
        expect(&mut new, &["A"]).await;
        p.say("zwei");
        expect(&mut new, &["Czwei"]).await;
        new.write_all(b"A\nA\n").await.unwrap();
        drop(p.texts);
        expect(&mut new, &[""]).await;
        drop(new);
        assert_eq!(p.delivery.await.unwrap(), (String::new(), Ok(())));
    }

    #[tokio::test]
    async fn inv11_a_crash_at_the_very_end_loses_nothing() {
        let p = proxy("end").await;
        let mut first = p.accept().await;
        first.write_all(b"A\n").await.unwrap();
        p.say("last");
        expect(&mut first, &["A", "Clast"]).await;
        drop(p.texts);
        expect(&mut first, &[""]).await;
        drop(first);
        let mut second = BufReader::new(p.listener.accept().await.unwrap().0);
        expect(&mut second, &["A", "Clast", ""]).await;
        second.write_all(b"A\nlast").await.unwrap();
        drop(second);
        assert_eq!(p.delivery.await.unwrap(), ("last".into(), Ok(())), "no text field: it comes back");
    }

    /// It keeps running after an update and ignores the request for acknowledgements.
    #[tokio::test]
    async fn inv11_a_proxy_of_an_older_version_works() {
        for returned in ["", " zwei"] {
            let p = proxy("old").await;
            let mut stream = p.accept().await;
            p.say("eins");
            drop(p.texts);
            expect(&mut stream, &["A", "Ceins", ""]).await;
            stream.write_all(returned.as_bytes()).await.unwrap();
            drop(stream);
            assert_eq!(p.delivery.await.unwrap(), (returned.into(), Ok(())));
        }
    }

    #[tokio::test]
    async fn inv11_text_comes_back_when_the_proxy_is_gone() {
        let p = proxy("gone").await;
        let stream = p.accept().await;
        p.say("eins");
        drop((stream, p.listener, p.file));
        p.texts.send(Text::Interim("zwei".into())).unwrap();
        let (text, result) = p.delivery.await.unwrap();
        assert_eq!(text, "eins zwei");
        assert!(result.is_err());
    }

    #[test]
    fn inv12_a_text_is_one_message() {
        assert_eq!(Text::Final("a\nR\n\rb".into()).line(), "Ca R b\n");
    }
}
