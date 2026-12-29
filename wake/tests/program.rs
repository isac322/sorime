//! The whole program with stand-ins for the microphone, `sorime` and the desktop, on a bus of its
//! own. The model takes the loudest sample of each piece for the score.
use futures_util::StreamExt;
use sorime::wake::{BUS_NAME, BUS_PATH, Entry, Measured, Trained, Word};
use sorime_wake::CHUNK;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::time::{sleep, timeout};
use zbus::{Connection, Proxy, connection::Builder, interface};

const RECORDER: &str = "#!/bin/sh\necho \"$@\" > \"$WORLD/arguments\"\necho $$ > \"$WORLD/recorder\"\nexec tail -c +1 -f \"$WORLD/microphone\"\n";
/// Ends by itself after some sound, if a pause of 3 seconds may end it.
const DICTATION: &str = "#!/bin/sh
[ \"$1 $2\" = '--stdin --silence' ] || exit 1
echo $$ > \"$XDG_RUNTIME_DIR/sorime.pid\"
if [ \"$3\" = 3000 ]; then head -c 120000; else cat; fi > \"$WORLD/part\"
: > \"$XDG_RUNTIME_DIR/sorime.pid\"
mv \"$WORLD/part\" \"$WORLD/dictated\"
";
/// Its microphone is off after a line on its standard input, and it runs until the next one.
const OTHER: &str = "#!/bin/sh\necho $$ > \"$XDG_RUNTIME_DIR/sorime.pid\"\nread line && echo stopping >> \"$XDG_RUNTIME_DIR/sorime.pid\"\nread line\n: > \"$XDG_RUNTIME_DIR/sorime.pid\"\n";

/// A field of a protobuf message that has a length: text, bytes or another message.
fn field(number: u8, content: impl AsRef<[u8]>) -> Vec<u8> {
    let content = content.as_ref();
    [&[number << 3 | 2, content.len() as u8 | 0x80, (content.len() >> 7) as u8], content].concat()
}

/// An ONNX model.
fn model() -> Vec<u8> {
    let float = |name: &str, columns: usize| {
        // `TensorShapeProto` of [1, columns].
        let shape = [field(1, [1 << 3, 1]), field(1, [1 << 3, columns as u8 | 0x80, (columns >> 7) as u8])].concat();
        let tensor = [vec![1 << 3, 1], field(2, shape)].concat();
        [field(1, name), field(2, field(1, tensor))].concat()
    };
    let node = |op: &str, input: &str, output: &str| [field(1, input), field(2, output), field(4, op)].concat();
    let graph = [
        field(1, node("ReduceMax", "chunk", "score")),
        field(1, node("Neg", "state", "state_out")),
        field(2, "loudest"),
        field(11, float("chunk", CHUNK)),
        field(11, float("state", 4)),
        field(12, float("score", 1)),
        field(12, float("state_out", 4)),
    ];
    // Version 8 of the format with version 13 of the operators.
    [vec![1 << 3, 8], field(7, graph.concat()), field(8, [2 << 3, 13])].concat()
}

async fn until(what: &str, mut reached: impl FnMut() -> bool) {
    let reached = async {
        while !reached() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(20), reached).await.expect(what);
}

/// Quiet sound in which every place is different from those around it.
fn sound(pieces: usize) -> Vec<i16> {
    (0..pieces * CHUNK).map(|i| (i % 599) as i16).collect()
}

/// Sound with the wake word in it, and the place where the word ends.
fn sound_with_word() -> (Vec<i16>, usize) {
    let mut all = sound(60);
    // The score rises above zero with the last sound of the word, and to the threshold later.
    for (piece, peak) in [(30, 4000), (31, 5000), (32, 30000)] {
        all[piece * CHUNK + 700] = peak;
    }
    (all, 31 * CHUNK)
}

#[derive(Clone, Debug, PartialEq)]
enum Picture {
    Theme(String),
    /// ARGB
    Drawn(Vec<u8>),
}

impl Picture {
    fn pixels(&self) -> &[[u8; 4]] {
        let Self::Drawn(data) = self else { panic!("{self:?} is not drawn") };
        data.as_chunks().0
    }

    fn has_dot(&self) -> bool {
        self.pixels().iter().filter(|[_, r, g, b]| *r > 200 && *g < 60 && *b < 80).count() > 40
    }

    /// The part that the dot never covers.
    fn upper_half(&self) -> &[[u8; 4]] {
        &self.pixels()[..self.pixels().len() * 9 / 22]
    }
}

struct Desktop;

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Desktop {
    fn register_status_notifier_item(&self, _service: &str) {}

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
}

struct World {
    dir: PathBuf,
    address: String,
    daemon: Child,
    program: Child,
    bus: Connection,
    _desktop: Option<Connection>,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn command(dir: &Path, address: &str, program: &str) -> Command {
    let mut command = Command::new(dir.join("bin").join(program));
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap());
    command.envs([("PATH", path.as_str()), ("DBUS_SESSION_BUS_ADDRESS", address), ("LC_ALL", "C")]);
    command.envs([("WORLD", dir), ("XDG_CONFIG_HOME", dir), ("XDG_DATA_HOME", dir), ("XDG_RUNTIME_DIR", dir)]);
    command
}

async fn desktop(address: &str) -> Connection {
    let builder = Builder::address(address).name("org.kde.StatusNotifierWatcher").serve_at("/StatusNotifierWatcher", Desktop);
    builder.build().await.unwrap()
}

impl World {
    async fn new(name: &str, with_desktop: bool) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join("other")).unwrap();
        // The program looks for `sorime` where it is itself.
        fs::hard_link(env!("CARGO_BIN_EXE_sorime-wake"), dir.join("bin/sorime-wake")).unwrap();
        for (file, script) in [("bin/pw-record", RECORDER), ("bin/sorime", DICTATION), ("other/sorime", OTHER)] {
            fs::write(dir.join(file), script).unwrap();
            fs::set_permissions(dir.join(file), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut word = Entry::create(&dir.join("sorime/wake"), Word { text: "Sorime".into(), language: "eo".into() }).unwrap();
        fs::write(word.dir.join("model.onnx"), model()).unwrap();
        word.finish(Trained { model: "model.onnx".into(), threshold: 0.5, measured: Measured::default() }).unwrap();
        fs::write(dir.join("sorime.toml"), format!("mode = \"wake\"\n[wake]\nword = \"{}\"\nsilence_ms = 3000\n", word.id)).unwrap();
        fs::write(dir.join("microphone"), "").unwrap();

        let mut daemon = Command::new("dbus-daemon").args(["--session", "--nofork", "--print-address"]).stdout(Stdio::piped()).spawn().expect("dbus-daemon is needed");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim().to_owned();
        let bus = Builder::address(address.as_str()).build().await.unwrap();
        let _desktop = if with_desktop { Some(desktop(&address).await) } else { None };
        let program = command(&dir, &address, "sorime-wake").spawn().unwrap();
        Self { dir, address, daemon, program, bus, _desktop }
    }

    async fn proxy(&self) -> Proxy<'static> {
        Proxy::new(&self.bus, BUS_NAME, BUS_PATH, BUS_NAME).await.unwrap()
    }

    async fn state(&self) -> String {
        // Not from the cache of the proxy, which can be older than the answer to a call.
        let get = self.bus.call_method(Some(BUS_NAME), BUS_PATH, Some("org.freedesktop.DBus.Properties"), "Get", &(BUS_NAME, "State")).await;
        get.ok().and_then(|m| String::try_from(m.body().deserialize::<zbus::OwnedVariant>().ok()?).ok()).unwrap_or_default()
    }

    async fn wait_for(&self, state: &str) {
        let reached = async {
            while self.state().await != state {
                sleep(Duration::from_millis(20)).await;
            }
        };
        if timeout(Duration::from_secs(20), reached).await.is_err() {
            panic!("{} instead of {state}", self.state().await);
        }
    }

    fn say(&self, sound: &[i16]) {
        let bytes: Vec<u8> = sound.iter().flat_map(|s| s.to_le_bytes()).collect();
        fs::OpenOptions::new().append(true).open(self.dir.join("microphone")).unwrap().write_all(&bytes).unwrap();
    }

    /// The name of the tray icon on the bus.
    async fn item(&self) -> String {
        let names = self.bus.call_method(Some("org.freedesktop.DBus"), "/", Some("org.freedesktop.DBus"), "ListNames", &()).await.unwrap();
        let names: Vec<String> = names.body().deserialize().unwrap();
        names.into_iter().find(|n| n.starts_with("org.kde.StatusNotifierItem-")).expect("there is an icon")
    }

    async fn property<T: TryFrom<zbus::OwnedVariant, Error: std::fmt::Debug>>(&self, name: &str) -> T {
        let (path, properties) = ("/StatusNotifierItem", Some("org.freedesktop.DBus.Properties"));
        let value = self.bus.call_method(Some(self.item().await), path, properties, "Get", &("org.kde.StatusNotifierItem", name)).await.unwrap();
        T::try_from(value.body().deserialize::<zbus::OwnedVariant>().unwrap()).unwrap()
    }

    /// The name of the picture in the theme, or the drawn picture.
    async fn icon(&self) -> Picture {
        let name: String = self.property("IconName").await;
        let drawn: Vec<(i32, i32, Vec<u8>)> = self.property("IconPixmap").await;
        assert!(name.is_empty() != drawn.is_empty(), "one of the two");
        drawn.into_iter().next().map_or(Picture::Theme(name), |(_, _, data)| Picture::Drawn(data))
    }

    async fn click(&self) {
        let interface = Some("org.kde.StatusNotifierItem");
        self.bus.call_method(Some(self.item().await), "/StatusNotifierItem", interface, "Activate", &(0, 0)).await.unwrap();
    }

    /// A dictation that the shortcut started, and the program knows it.
    async fn other(&self) -> Child {
        let other = Command::new(self.dir.join("other/sorime")).env("XDG_RUNTIME_DIR", &self.dir).stdin(Stdio::piped()).spawn().unwrap();
        until("the other dictation runs", || !fs::read_to_string(self.dir.join("sorime.pid")).unwrap_or_default().is_empty()).await;
        self.say(&[0; CHUNK]);
        self.wait_for("dictating_by_key").await;
        other
    }

    /// The pictures of the icon while a second and a half of silence is heard, each time it changes.
    async fn icons(&self) -> Vec<Picture> {
        let mut icons = Vec::new();
        for _ in 0..75 {
            self.say(&[0; CHUNK]);
            sleep(Duration::from_millis(20)).await;
            icons.push(self.icon().await);
        }
        icons.dedup();
        icons
    }

    /// What the last dictation got, when it is at its end.
    async fn dictated(&self) -> Vec<i16> {
        let file = self.dir.join("dictated");
        until("a dictation", || file.exists()).await;
        let bytes = fs::read(&file).unwrap();
        fs::remove_file(file).unwrap();
        bytes.as_chunks().0.iter().map(|s| i16::from_le_bytes(*s)).collect()
    }

    /// Whether the recorder runs that was started last.
    fn records(&self) -> bool {
        let pid = fs::read_to_string(self.dir.join("recorder")).unwrap_or_default();
        !pid.is_empty() && fs::read_to_string(format!("/proc/{}/stat", pid.trim())).is_ok_and(|s| !s.contains(") Z"))
    }
}

#[tokio::test]
async fn inv11_all_sound_after_the_word_arrives_once() {
    let world = World::new("after", true).await;
    let (sound, end) = sound_with_word();
    world.wait_for("listening").await;
    for _ in 0..2 {
        // In odd pieces, as a pipe can deliver them.
        sound.chunks(1777).for_each(|piece| world.say(piece));
        world.say(&[0; 60 * CHUNK]);
        let expected = [&sound[end..], &[0; 60 * CHUNK]].concat();
        let dictated = world.dictated().await;
        assert!(dictated.len() >= sound.len() - end, "{} samples", dictated.len());
        assert!(dictated.len() < expected.len(), "it ends after the silence");
        assert!(dictated == expected[..dictated.len()], "every sample is there once, and none from before");
        world.wait_for("listening").await;
    }
}

#[tokio::test]
async fn inv13_pausing_ends_the_recording() {
    let world = World::new("pause", true).await;
    let proxy = world.proxy().await;
    world.say(&sound(10));
    world.wait_for("listening").await;
    until("it records", || world.records()).await;
    proxy.call_method("Pause", &()).await.unwrap();
    world.wait_for("paused").await;
    until("the recorder has ended", || !world.records()).await;
    proxy.call_method("Resume", &()).await.unwrap();
    world.wait_for("listening").await;
    until("it records again", || world.records()).await;

    // A second program leaves everything to the first.
    assert!(command(&world.dir, &world.address, "sorime-wake").status().unwrap().success());
    // Without the mode it does not listen.
    fs::write(world.dir.join("sorime.toml"), "mode = \"button\"").unwrap();
    proxy.call_method("Reload", &()).await.unwrap();
    world.wait_for("off").await;
    sleep(Duration::from_millis(200)).await;
    assert!(!world.records());
}

#[tokio::test]
async fn inv13_it_listens_only_if_the_desktop_shows_it() {
    let mut world = World::new("shown", false).await;
    world.wait_for("error").await;
    sleep(Duration::from_millis(300)).await;
    assert!(!world.dir.join("recorder").exists());
    world._desktop = Some(desktop(&world.address).await);
    world.wait_for("listening").await;
    world._desktop.take().unwrap().close().await.unwrap();
    world.wait_for("error").await;
    sleep(Duration::from_millis(200)).await;
    assert!(!world.records());
}

#[tokio::test]
async fn a_changed_microphone_is_used_at_once() {
    let world = World::new("source", true).await;
    world.wait_for("listening").await;
    let file = world.dir.join("sorime.toml");
    let config = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("source = \"another\"\n{config}")).unwrap();
    world.proxy().await.call_method("Reload", &()).await.unwrap();
    let arguments = || fs::read_to_string(world.dir.join("arguments")).unwrap_or_default();
    until("it records from the new microphone", || arguments().contains("another")).await;
}

#[tokio::test]
async fn inv13_it_ends_with_the_session() {
    let mut world = World::new("session", true).await;
    world.wait_for("listening").await;
    world.daemon.kill().unwrap();
    until("the program has ended", || world.program.try_wait().unwrap().is_some()).await;
    assert!(!world.records(), "it still records");
}

#[tokio::test]
async fn inv11_another_dictation_is_left_alone() {
    let world = World::new("other", true).await;
    let (sound, _) = sound_with_word();
    let mut other = Command::new(world.dir.join("other/sorime")).env("XDG_RUNTIME_DIR", &world.dir).stdin(Stdio::piped()).spawn().unwrap();
    until("the other dictation runs", || !fs::read_to_string(world.dir.join("sorime.pid")).unwrap_or_default().is_empty()).await;
    world.say(&sound);
    world.wait_for("dictating_by_key").await;
    sleep(Duration::from_millis(500)).await;
    assert!(other.try_wait().unwrap().is_none());
    assert!(!world.dir.join("part").exists() && !world.dir.join("dictated").exists());
    drop(other.stdin.take());
    other.wait().unwrap();
    world.say(&sound);
    world.say(&[0; 60 * CHUNK]);
    world.dictated().await;
}

#[tokio::test]
async fn testing_only_reports() {
    let world = World::new("testing", true).await;
    world.wait_for("listening").await;
    let window = Builder::address(world.address.as_str()).build().await.unwrap();
    let proxy = Proxy::new(&window, BUS_NAME, BUS_PATH, BUS_NAME).await.unwrap();
    let mut heard = proxy.receive_signal("Heard").await.unwrap();
    let mut levels = proxy.receive_property_changed::<f64>("Level").await;
    proxy.call_method("SetTesting", &true).await.unwrap();
    proxy.call_method("Watch", &()).await.unwrap();
    let (sound, _) = sound_with_word();
    world.say(&sound);
    assert!(timeout(Duration::from_secs(5), heard.next()).await.unwrap().is_some());
    assert!(timeout(Duration::from_secs(5), levels.next()).await.unwrap().is_some());
    sleep(Duration::from_millis(300)).await;
    assert!(!world.dir.join("part").exists() && !world.dir.join("dictated").exists());
    // The window is closed without a word.
    window.close().await.unwrap();
    sleep(Duration::from_millis(300)).await;
    world.say(&sound);
    world.say(&[0; 60 * CHUNK]);
    world.dictated().await;
}

#[tokio::test]
async fn inv13_the_icon_tells_what_started_a_dictation() {
    let world = World::new("icon", true).await;
    world.wait_for("listening").await;
    let file = world.dir.join("sorime.toml");
    // Longer than the test.
    let config = fs::read_to_string(&file).unwrap().replace("3000", "60000");
    let change = async |config: &str| {
        fs::write(&file, config).unwrap();
        world.proxy().await.call_method("Reload", &()).await.unwrap();
    };
    change(&config).await;
    assert_eq!(world.icons().await, [Picture::Theme("audio-input-microphone".into())], "it does not blink while it only listens");

    // Only the dot blinks, and what started the dictation stays.
    let blinks = |icons: &[Picture]| {
        assert!(icons.len() > 1 && icons.windows(2).all(|i| i[0].has_dot() != i[1].has_dot() && i[0].upper_half() == i[1].upper_half()));
    };
    let mut other = world.other().await;
    let by_key = world.icons().await;
    blinks(&by_key);
    change(&format!("blink = false\n{config}")).await;
    sleep(Duration::from_millis(200)).await;
    let steady = world.icons().await;
    assert!(steady.len() == 1 && steady[0].has_dot(), "the user does not want it to blink");
    // Its microphone is off, and its last text is on its way.
    let mut input = other.stdin.take().unwrap();
    input.write_all(b"\n").unwrap();
    until("the other dictation has stopped", || fs::read_to_string(world.dir.join("sorime.pid")).unwrap().contains("stopping")).await;
    world.say(&[0; CHUNK]);
    world.wait_for("finishing").await;
    let finishing = world.icon().await;
    assert!(!finishing.has_dot() && finishing.upper_half() == steady[0].upper_half());
    drop(input);
    other.wait().unwrap();

    change(&config).await;
    world.say(&sound_with_word().0);
    world.wait_for("dictating").await;
    let by_word = world.icons().await;
    blinks(&by_word);
    assert_ne!(by_word[0].upper_half(), by_key[0].upper_half());
}

#[tokio::test]
async fn inv13_a_click_on_the_icon_ends_a_dictation() {
    let world = World::new("click", true).await;
    world.wait_for("listening").await;
    // Only the click can end it within the test.
    let file = world.dir.join("sorime.toml");
    let config = fs::read_to_string(&file).unwrap().replace("3000", "60000");
    fs::write(&file, config).unwrap();
    world.proxy().await.call_method("Reload", &()).await.unwrap();

    let mut other = world.other().await;
    world.click().await;
    until("the click has ended it", || other.try_wait().unwrap().is_some()).await;
    world.say(&[0; CHUNK]);
    world.wait_for("listening").await;

    world.say(&sound_with_word().0);
    world.wait_for("dictating").await;
    world.click().await;
    world.dictated().await;
    world.say(&[0; CHUNK]);
    world.wait_for("listening").await;

    // Without one a click still switches the microphone off.
    world.click().await;
    world.wait_for("paused").await;
    until("the recorder has ended", || !world.records()).await;
}

#[tokio::test]
async fn inv13_a_pause_ends_a_dictation_of_the_shortcut() {
    let world = World::new("pause-other", true).await;
    world.wait_for("listening").await;
    let mut other = world.other().await;
    world.proxy().await.call_method("Pause", &()).await.unwrap();
    until("the pause has ended it", || other.try_wait().unwrap().is_some()).await;
    world.wait_for("paused").await;
}
