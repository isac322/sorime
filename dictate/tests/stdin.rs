//! `sorime` with sound from standard input, and stand-ins for the model, the proxy and the recorder.
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use tokio_tungstenite::tungstenite;

const MODEL: &str = "#!/bin/sh\nread job\necho R\ncat > \"$WORLD/heard\"\necho Chello\necho D\n";
const RECORDER: &str = "#!/bin/sh\nhead -c 32000 /dev/zero\n";

/// A program cannot start while it is open for writing, also in a process that another test just forked.
static PROGRAMS: Mutex<()> = Mutex::new(());

struct World {
    dir: PathBuf,
    lines: mpsc::Receiver<String>,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl World {
    fn new(name: &str) -> Self {
        // The path of a socket has to be short.
        let dir = std::env::temp_dir().join(format!("sorime-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("bin")).unwrap();
        let programs = PROGRAMS.lock();
        fs::copy(env!("CARGO_BIN_EXE_sorime"), dir.join("bin/sorime")).unwrap();
        for (file, script) in [("sorime-local", MODEL), ("pw-record", RECORDER), ("notify-send", "#!/bin/sh\n")] {
            let file = dir.join("bin").join(file);
            fs::write(&file, script).unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        drop(programs);
        fs::write(dir.join("model"), "").unwrap();
        let config = format!("provider = \"local\"\nnotifications = false\nkeep_awake = false\n[providers.local]\nmodel = \"{}\"\n", dir.join("model").display());
        fs::write(dir.join("sorime.toml"), config).unwrap();
        let listener = UnixListener::bind(dir.join("sorime.sock")).unwrap();
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for mut stream in listener.incoming().map_while(Result::ok) {
                for line in BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok) {
                    if line.starts_with(['A', 'C']) {
                        let _ = stream.write_all(b"A\n");
                    }
                    let _ = sender.send(line);
                }
            }
        });
        Self { dir, lines }
    }

    fn start(&self, arguments: &[&str]) -> Child {
        let path = format!("{}:{}", self.dir.join("bin").display(), std::env::var("PATH").unwrap());
        let mut command = Command::new(self.dir.join("bin/sorime"));
        command.envs([("PATH", path.as_str()), ("LC_ALL", "C")]);
        command.envs([("WORLD", &self.dir), ("XDG_CONFIG_HOME", &self.dir), ("XDG_DATA_HOME", &self.dir), ("XDG_RUNTIME_DIR", &self.dir)]);
        let _programs = PROGRAMS.lock();
        command.args(arguments).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    }

    fn heard(&self) -> Vec<u8> {
        fs::read(self.dir.join("heard")).unwrap_or_default()
    }

    fn wait_until_heard(&self, bytes: usize) {
        let start = Instant::now();
        while self.heard().len() < bytes {
            assert!(start.elapsed() < Duration::from_secs(20), "{} of {bytes} bytes", self.heard().len());
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn texts(&self) -> Vec<String> {
        self.lines.try_iter().filter(|line| line != "A").collect()
    }
}

/// Two and a half seconds and one sample.
fn sound() -> Vec<u8> {
    (0..40_001).flat_map(|i| ((i % 30_011) as i16).to_le_bytes()).collect()
}

fn succeeds(child: Child) {
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

fn write(child: &mut Child, bytes: &[u8]) {
    child.stdin.as_mut().unwrap().write_all(bytes).unwrap();
}

#[test]
fn inv11_the_end_of_standard_input_is_a_normal_end() {
    let world = World::new("end");
    let mut dictation = world.start(&["--stdin"]);
    // In pieces that divide samples.
    sound().chunks(4097).for_each(|piece| write(&mut dictation, piece));
    drop(dictation.stdin.take());
    succeeds(dictation);
    assert!(world.heard() == sound(), "every sample arrives once");
    assert_eq!(world.texts(), ["Chello"]);

    // The end of a recording from the microphone is a failure.
    let output = world.start(&[]).wait_with_output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("The recording stopped."));
}

#[test]
fn inv11_silence_ends_a_dictation_of_the_wake_word() {
    let world = World::new("silence");
    let mut dictation = world.start(&["--stdin", "--silence", "500"]);
    let input = dictation.stdin.take().unwrap();
    // The writer goes on, as a microphone does.
    let writer = thread::spawn(move || {
        let mut input = input;
        while input.write_all(&[0; 3200]).is_ok() {
            thread::sleep(Duration::from_millis(100));
        }
    });
    succeeds(dictation);
    writer.join().unwrap();
    assert!(world.heard().len() >= 16_000, "{} bytes", world.heard().len());
    assert_eq!(world.texts(), ["Chello"]);
}

/// A service that says each of `texts` after half a second of sound. Then it tells how long it still gets sound.
fn service(texts: &'static [&str]) -> (String, thread::JoinHandle<Duration>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let service = thread::spawn(move || {
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        socket.read().unwrap();
        socket.send(r#"{"setupComplete":{}}"#.into()).unwrap();
        let (mut texts, mut last_text) = (texts.iter(), Instant::now());
        for piece in 1.. {
            let message = socket.read().unwrap();
            if !message.to_text().unwrap().contains(r#""audio""#) {
                break;
            }
            if piece % 5 == 0
                && let Some(text) = texts.next()
            {
                socket.send(format!(r#"{{"serverContent":{text}}}"#).into()).unwrap();
                last_text = Instant::now();
            }
        }
        assert!(texts.next().is_none(), "it ended while there was new text");
        let rest = last_text.elapsed();
        // The end of a sentence that was not over.
        let _ = socket.send(r#"{"serverContent":{"inputTranscription":{"text":"rest"}}}"#.into());
        while socket.read().is_ok() {}
        rest
    });
    (address, service)
}

/// A second of a vowel, which counts as speech.
fn voice() -> Vec<u8> {
    let sample = |i: i32| {
        let time = i as f32 / 16_000.0;
        let near = |frequency: f32, formant: f32| (-((frequency - formant) / 150.0).powi(2)).exp();
        let tone = |n: i32| {
            let frequency = 125.0 * n as f32;
            let loudness = near(frequency, 700.0) + 0.6 * near(frequency, 1200.0) + 0.3 * near(frequency, 2600.0);
            loudness * (std::f32::consts::TAU * frequency * time).sin()
        };
        // Four syllables.
        let syllable = (std::f32::consts::TAU * 2.0 * time).sin().abs();
        ((1..30).map(tone).sum::<f32>() * syllable * 4000.0) as i16
    };
    (0..16_000).flat_map(|i| sample(i).to_le_bytes()).collect()
}

/// The pause is a second, and somebody else goes on speaking.
fn dictate_in_noise(name: &str, model: &str, texts: &'static [&str]) -> (Duration, Vec<String>) {
    dictate(name, model, texts, "1000", 20)
}

/// Speech of some seconds, then silence, of which half a second passes in a tenth.
fn dictate(name: &str, model: &str, texts: &'static [&str], pause: &str, seconds: usize) -> (Duration, Vec<String>) {
    let world = World::new(name);
    let (address, service) = service(texts);
    let config = format!(
        "provider = \"gemini\"\nnotifications = false\nkeep_awake = false\ninterim = false\n[providers.gemini]\nmodel = \"{model}\"\nbase_url = \"{address}\"\napi_key_command = \"echo key\"\n"
    );
    fs::write(world.dir.join("sorime.toml"), config).unwrap();
    let mut dictation = world.start(&["--stdin", "--silence", pause]);
    let mut input = dictation.stdin.take().unwrap();
    let writer = thread::spawn(move || {
        for piece in voice().repeat(seconds).chunks(3200).chain(std::iter::repeat(&[0; 16_000][..])) {
            if input.write_all(piece).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    });
    succeeds(dictation);
    writer.join().unwrap();
    (service.join().unwrap(), world.texts())
}

#[test]
fn inv11_the_end_of_a_sentence_starts_the_pause() {
    // Together longer than the pause.
    let texts = &[
        r#"{"interimInputTranscription":{"text":"a"}}"#,
        r#"{"interimInputTranscription":{"text":"a b"}}"#,
        r#"{"interimInputTranscription":{"text":"a b c"}}"#,
        r#"{"interimInputTranscription":{"text":"a b c d"}}"#,
        r#"{"inputTranscription":{"text":"a b c d."}}"#,
    ];
    let (rest, texts) = dictate_in_noise("sentence", "", texts);
    assert!((0.9..1.8).contains(&rest.as_secs_f32()), "{rest:?}");
    assert_eq!(texts[0], "Ca b c d.");
}

#[test]
fn inv11_the_last_word_starts_the_pause_if_its_sentence_does_not_end() {
    let texts = &[r#"{"interimInputTranscription":{"text":"a"}}"#, r#"{"interimInputTranscription":{"text":"a b"}}"#];
    // Its text shows that a model of the user is a live one.
    let (rest, texts) = dictate_in_noise("word", "my-own-model", texts);
    // Until the first text a dictation gets more time, which is over by then.
    assert!((0.9..1.8).contains(&rest.as_secs_f32()), "{rest:?}");
    assert_eq!(texts, ["Crest"], "the text after the end is not lost");
}

#[test]
fn inv11_text_that_comes_late_is_waited_for() {
    // The speech was much longer ago than a text usually needs.
    let (_, texts) = dictate("late", "", &[], "4500", 1);
    assert_eq!(texts, ["Crest"]);
}

/// Dictates a second of speech to a service that never gives text for it. It sends the first
/// messages at the beginning and the others after the end. Returns the error, empty after a success.
fn dictate_without_text(name: &str, first: &'static [&str], last: &'static [&str], answers: bool) -> String {
    let world = World::new(name);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let config = format!(
        "provider = \"gemini\"\nnotifications = false\nkeep_awake = false\n[providers.gemini]\nbase_url = \"http://{}\"\napi_key_command = \"echo key\"\n",
        listener.local_addr().unwrap()
    );
    fs::write(world.dir.join("sorime.toml"), config).unwrap();
    let (over, is_over) = mpsc::channel::<()>();
    let service = thread::spawn(move || {
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        socket.read().unwrap();
        socket.send(r#"{"setupComplete":{}}"#.into()).unwrap();
        first.iter().for_each(|m| socket.send((*m).into()).unwrap());
        while !socket.read().unwrap().to_text().unwrap().contains("audioStreamEnd") {}
        last.iter().for_each(|m| socket.send((*m).into()).unwrap());
        // Reading also answers pings.
        while answers && socket.read().is_ok() {}
        let _ = is_over.recv();
    });
    let mut dictation = world.start(&["--stdin"]);
    write(&mut dictation, &voice());
    drop(dictation.stdin.take());
    let output = dictation.wait_with_output().unwrap();
    drop(over);
    service.join().unwrap();
    assert_eq!(world.texts(), [""; 0]);
    let error = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.success(), error.is_empty(), "{error}");
    error
}

const SPEECH_STARTS: &str = r#"{"voiceActivity":{"type":"ACTIVITY_START","audioOffset":"0.1s"}}"#;
const SPEECH_ENDS: &str = r#"{"voiceActivity":{"type":"ACTIVITY_END","audioOffset":"1s"}}"#;

#[test]
fn inv11_speech_that_the_service_heard_is_not_lost_silently() {
    let error = dictate_without_text("heard", &[SPEECH_STARTS], &[], true);
    assert!(error.contains("The last words may be missing"), "{error}");
}

#[test]
fn inv11_a_dead_connection_at_the_end_is_not_a_success() {
    let error = dictate_without_text("dead", &[], &[], false);
    assert!(error.contains("The last words may be missing"), "{error}");
}

#[test]
fn inv11_noise_without_text_is_not_a_failure() {
    assert_eq!(dictate_without_text("noise", &[], &[], true), "");
    assert_eq!(dictate_without_text("hum", &[SPEECH_STARTS], &[SPEECH_ENDS], true), "");
    // Gemini does not end what it noticed only after the end of the recording.
    assert_eq!(dictate_without_text("click", &[], &[SPEECH_STARTS], true), "");
}

#[test]
fn inv11_a_dictation_waits_for_its_first_text() {
    let (rest, _) = dictate_in_noise("first", "", &[]);
    assert!((2.9..4.0).contains(&rest.as_secs_f32()), "{rest:?}");
}

#[test]
fn inv11_the_shortcut_stops_a_dictation_from_standard_input() {
    let world = World::new("shortcut");
    let mut dictation = world.start(&["--stdin"]);
    write(&mut dictation, &sound());
    world.wait_until_heard(76_800);
    // The wake word does not end what is running, but the shortcut does.
    let mut second = world.start(&["--stdin"]);
    drop(second.stdin.take());
    succeeds(second);
    thread::sleep(Duration::from_millis(300));
    assert!(dictation.try_wait().unwrap().is_none(), "it still runs");
    succeeds(world.start(&[]));
    // Whoever writes notices nothing until the program ends, and keeps its end of the pipe.
    let input = dictation.stdin.take();
    succeeds(dictation);
    drop(input);
    // The last millisecond waited for more in the resampler.
    let heard = world.heard();
    assert!(heard.len() >= sound().len() - 32 && sound().starts_with(&heard), "{} bytes", heard.len());
    assert_eq!(world.texts(), ["Chello"]);
}
