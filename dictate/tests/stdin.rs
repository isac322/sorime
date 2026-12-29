//! `sorime` with sound from standard input, and stand-ins for the model, the proxy and the recorder.
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const MODEL: &str = "#!/bin/sh\nread job\necho R\ncat > \"$WORLD/heard\"\necho Chello\necho D\n";
const RECORDER: &str = "#!/bin/sh\nhead -c 32000 /dev/zero\n";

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
        fs::copy(env!("CARGO_BIN_EXE_sorime"), dir.join("bin/sorime")).unwrap();
        for (file, script) in [("sorime-local", MODEL), ("pw-record", RECORDER), ("notify-send", "#!/bin/sh\n")] {
            let file = dir.join("bin").join(file);
            fs::write(&file, script).unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
        }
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
