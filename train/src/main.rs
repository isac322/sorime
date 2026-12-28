//! `sorime-train <id>` trains a wake word and tells its progress on standard output.
//!
//! The work is done by a process of its own for each stage: a graphics driver can end the process
//! at any time, and the memory of the graphics card is free again afterwards.
//!
//! The word and the recordings of the user stay here; only the files in `sorime::models` are downloaded.
mod augment;
mod batch;
mod export;
mod fit;
mod gpu;
mod learn;
mod letters;
mod measure;
mod net;
mod phrase;
mod progress;
mod resample;
mod sound;
mod work;

use progress::{Steps, is_stopped, print, set_worker, stop_on_signals};
use sorime::{
    i18n::{self, tr},
    models,
    wake::{self, Entry, Progress, Stage},
};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::process::ExitStatusExt,
    path::Path,
    process::{Command, ExitCode, Stdio},
};
use work::Work;

const STAGES: [&str; 2] = ["train", "measure"];
/// A worker that ends without a result this often in a row will not get further.
const ATTEMPTS: usize = 4;

/// None if another process has it. The file is unlocked when it is closed.
fn lock(path: &Path) -> Result<Option<File>, String> {
    let error = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = OpenOptions::new().append(true).create(true).open(path).map_err(error)?;
    if file.try_lock().is_err() {
        return Ok(None);
    }
    file.set_len(0).and_then(|()| file.write_all(std::process::id().to_string().as_bytes())).map_err(error)?;
    Ok(Some(file))
}

fn download(entry: &Entry) -> Result<(), String> {
    let files = models::training(&entry.word.language);
    if files.is_empty() {
        return Err(tr("No wake word can be trained in this language."));
    }
    let total: u64 = files.iter().map(|m| m.bytes).sum();
    let (there, missing): (Vec<_>, Vec<_>) = files.into_iter().partition(|m| m.is_downloaded());
    if missing.is_empty() {
        return Ok(());
    }
    let mut done: u64 = there.iter().map(|m| m.bytes).sum();
    let mut steps = Steps::new(Stage::Download, done, total);
    for model in missing {
        model.download(|bytes| {
            steps.show(done + bytes);
            true
        })?;
        done += model.bytes;
    }
    Ok(())
}

/// Does one stage, or the rest of it.
fn work(entry: Entry, stage: &str, parts: usize) -> Result<(), String> {
    let work = Work::open(&entry).map_err(|e| e.to_string())?;
    match stage {
        "train" => learn::learn(&entry, &work, parts),
        "measure" => measure::measure(entry, work),
        _ => Err("unknown stage".into()),
    }
}

/// How far the work is, to see whether a worker that crashed got further.
fn state(entry: &Entry) -> Option<std::time::SystemTime> {
    fs::metadata(entry.dir.join("work/learned.safetensors")).and_then(|m| m.modified()).ok()
}

/// Lets workers do a stage until it is done. Returns false if it was stopped.
fn stage(entry: &Entry, name: &str) -> Result<bool, String> {
    let program = env::current_exe().map_err(|e| e.to_string())?;
    let (mut parts, mut failures) = (1, 0);
    loop {
        let before = state(entry);
        let mut worker = Command::new(&program)
            .args([&entry.id, name, &parts.to_string()])
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        set_worker(worker.id());
        let status = worker.wait();
        set_worker(0);
        let status = status.map_err(|e| e.to_string())?;
        if is_stopped() {
            return Ok(false);
        }
        match status.code() {
            Some(0) => return Ok(true),
            // It has told why.
            Some(FAILED) => return Err(String::new()),
            _ => {}
        }
        eprintln!("the worker for {name} ended with {:?}, signal {:?}", status.code(), status.signal());
        failures = if state(entry) == before { failures + 1 } else { 1 };
        if failures == ATTEMPTS {
            return Err(if name == "train" { tr("The graphics card has too little free memory. Close other programs that use it, and start the training again to continue.") } else { tr("The training stopped unexpectedly. Start it again to continue.") });
        }
        // Burn cannot report that memory is missing.
        parts = (parts * 2).min(8);
    }
}

/// Of a worker that printed its problem.
const FAILED: i32 = 3;

/// Returns whether the training is complete. An empty problem was printed already.
fn train(entry: &Entry) -> Result<bool, String> {
    let directory = models::data_dir().join("training");
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let Some(_gpu) = lock(&directory.join("gpu.lock"))? else {
        return Err(tr("Another wake word is being trained. Wait until it is finished."));
    };
    gpu::choose()?;
    download(entry)?;
    for name in STAGES {
        if !stage(entry, name)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn notify(text: &str, urgency: &str) {
    let _ = Command::new("notify-send")
        .args(["-a", "Sorime", "-i", "audio-input-microphone", "-u", urgency, &tr("Wake word"), text])
        .stdout(Stdio::null())
        .status();
}

fn run(id: &str) -> Result<(), String> {
    let entry = Entry::load(&wake::dir(), id).map_err(|e| e.to_string())?;
    let Some(_lock) = lock(&entry.dir.join("training.lock"))? else { return Ok(()) };
    match train(&entry) {
        Ok(true) => {
            print(&Progress::Finished);
            notify(&tr("The training is finished."), "normal");
        }
        Ok(false) => {}
        Err(message) => {
            if !message.is_empty() {
                print(&Progress::Failed { message });
            }
            notify(&tr("The training failed. Open Sorime Settings to see why."), "critical");
        }
    }
    Ok(())
}

fn worker(id: &str, stage: &str, parts: &str) -> i32 {
    // SAFETY: only sets a flag of this process. Without its parent nobody would stop it.
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) };
    let result = Entry::load(&wake::dir(), id).map_err(|e| e.to_string()).and_then(|e| work(e, stage, parts.parse().unwrap_or(1)));
    match result {
        Ok(()) => 0,
        Err(message) => {
            print(&Progress::Failed { message });
            FAILED
        }
    }
}

fn main() -> ExitCode {
    i18n::init();
    stop_on_signals();
    let arguments: Vec<String> = env::args().skip(1).collect();
    let code = match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [id] => match run(id) {
            Ok(()) => 0,
            Err(message) => {
                print(&Progress::Failed { message });
                1
            }
        },
        [id, stage, parts] => worker(id, stage, parts),
        _ => {
            eprintln!("sorime-train <id>");
            2
        }
    };
    // Without the work that libraries do at the end: a thread of the NVIDIA driver crashes there
    // now and then. Everything is written already.
    unsafe { libc::_exit(code) }
}
