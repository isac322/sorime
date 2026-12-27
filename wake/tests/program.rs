//! The whole program with stand-ins for the microphone, `sorime` and the desktop, on a bus of its
//! own. The model takes the loudest sample of each piece for the score.
use futures_util::StreamExt;
use prost::Message;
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
use tract_onnx::pb;
use zbus::{Connection, Proxy, connection::Builder, interface};

const RECORDER: &str = "#!/bin/sh\necho \"$@\" > \"$WORLD/arguments\"\necho $$ > \"$WORLD/recorder\"\nexec tail -c +1 -f \"$WORLD/microphone\"\n";
const DICTATION: &str = "#!/bin/sh
[ \"$1\" = --stdin ] || exit 1
echo $$ > \"$XDG_RUNTIME_DIR/sorime.pid\"
cat > \"$WORLD/part\"
: > \"$XDG_RUNTIME_DIR/sorime.pid\"
mv \"$WORLD/part\" \"$WORLD/dictated\"
";
/// Runs until its standard input ends.
const OTHER: &str = "#!/bin/sh\necho $$ > \"$XDG_RUNTIME_DIR/sorime.pid\"\nread line\n: > \"$XDG_RUNTIME_DIR/sorime.pid\"\n";

fn model() -> Vec<u8> {
    let float = |name: &str, dims: &[i64]| {
        let dim = |d: &i64| pb::tensor_shape_proto::Dimension { value: Some(pb::tensor_shape_proto::dimension::Value::DimValue(*d)), ..Default::default() };
        let tensor = pb::type_proto::Tensor { elem_type: 1, shape: Some(pb::TensorShapeProto { dim: dims.iter().map(dim).collect() }) };
        let r#type = pb::TypeProto { value: Some(pb::type_proto::Value::TensorType(tensor)), ..Default::default() };
        pb::ValueInfoProto { name: name.into(), r#type: Some(r#type), ..Default::default() }
    };
    let node = |op: &str, input: &str, output: &str| pb::NodeProto { op_type: op.into(), input: vec![input.into()], output: vec![output.into()], ..Default::default() };
    let graph = pb::GraphProto {
        name: "loudest".into(),
        node: vec![node("ReduceMax", "chunk", "score"), node("Neg", "state", "state_out")],
        input: vec![float("chunk", &[1, CHUNK as i64]), float("state", &[1, 4])],
        output: vec![float("score", &[1, 1]), float("state_out", &[1, 4])],
        ..Default::default()
    };
    let opset = pb::OperatorSetIdProto { version: 13, ..Default::default() };
    pb::ModelProto { ir_version: 8, opset_import: vec![opset], graph: Some(graph), ..Default::default() }.encode_to_vec()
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
        word.finish(Trained { model: "model.onnx".into(), threshold: 0.5, margin: None, measured: Measured::default() }).unwrap();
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

    /// What the last dictation got, when it is at its end.
    async fn dictated(&self) -> Vec<i16> {
        let file = self.dir.join("dictated");
        let there = async {
            while !file.exists() {
                sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(Duration::from_secs(20), there).await.expect("a dictation");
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
    assert!(world.records());
    proxy.call_method("Pause", &()).await.unwrap();
    world.wait_for("paused").await;
    timeout(Duration::from_secs(5), async {
        while world.records() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the recorder has ended");
    proxy.call_method("Resume", &()).await.unwrap();
    world.wait_for("listening").await;
    timeout(Duration::from_secs(5), async {
        while !world.records() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("it records again");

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
    let changed = async {
        while !fs::read_to_string(world.dir.join("arguments")).unwrap().contains("another") {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), changed).await.expect("it records from the new microphone");
}

#[tokio::test]
async fn inv13_it_ends_with_the_session() {
    let mut world = World::new("session", true).await;
    world.wait_for("listening").await;
    world.daemon.kill().unwrap();
    let ended = timeout(Duration::from_secs(5), async {
        while world.program.try_wait().unwrap().is_none() {
            sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(ended.await.is_ok(), "it still runs");
    assert!(!world.records(), "it still records");
}

#[tokio::test]
async fn inv11_another_dictation_is_left_alone() {
    let world = World::new("other", true).await;
    let (sound, _) = sound_with_word();
    let mut other = Command::new(world.dir.join("other/sorime")).env("XDG_RUNTIME_DIR", &world.dir).stdin(Stdio::piped()).spawn().unwrap();
    timeout(Duration::from_secs(5), async {
        while fs::read_to_string(world.dir.join("sorime.pid")).unwrap_or_default().is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    world.say(&sound);
    world.wait_for("dictating").await;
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
    let signal = timeout(Duration::from_secs(5), heard.next()).await.unwrap().unwrap();
    let (accepted, score, margin): (bool, f64, f64) = signal.body().deserialize().unwrap();
    assert!(accepted && score > 0.9 && margin.is_nan());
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
