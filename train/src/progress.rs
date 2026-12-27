//! What the window learns about a training, and how it stops one.
use sorime::wake::{Progress, Stage};
use std::{
    io::{self, Write},
    sync::atomic::{AtomicBool, AtomicI32, Ordering},
    time::{Duration, Instant},
};

static STOPPED: AtomicBool = AtomicBool::new(false);
/// Whether this process looks at `is_stopped` itself, because it has something to finish.
static ORDERLY: AtomicBool = AtomicBool::new(false);
/// The process that does the work, or 0.
static WORKER: AtomicI32 = AtomicI32::new(0);

/// Whether the user stopped the training.
pub fn is_stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

/// While this is on, a stop waits until this process looks for it. Otherwise the process ends at
/// once, which is safe because files are complete or continued.
pub fn stop_orderly(on: bool) {
    ORDERLY.store(on, Ordering::SeqCst);
}

pub fn set_worker(pid: u32) {
    WORKER.store(pid as i32, Ordering::SeqCst);
    if pid != 0 && is_stopped() {
        stop(libc::SIGTERM);
    }
}

extern "C" fn stop(_: libc::c_int) {
    STOPPED.store(true, Ordering::SeqCst);
    let worker = WORKER.load(Ordering::SeqCst);
    if worker > 0 {
        // SAFETY: a signal handler may call kill. The worker is a child that was not waited for.
        unsafe { libc::kill(worker, libc::SIGTERM) };
    } else if !ORDERLY.load(Ordering::SeqCst) {
        // SAFETY: a signal handler may call _exit.
        unsafe { libc::_exit(0) };
    }
}

pub fn stop_on_signals() {
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: the handler uses only atomics, kill and _exit.
        unsafe { libc::signal(signal, stop as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
}

pub fn print(progress: &Progress) {
    let mut line = serde_json::to_vec(progress).expect("plain values");
    line.push(b'\n');
    // In one piece. Nobody has to read it.
    let _ = io::stdout().write_all(&line).and_then(|()| io::stdout().flush());
}

pub struct Steps {
    stage: Stage,
    total: u64,
    /// When this run finished its first piece, and what was done by then. Before that it prepares.
    start: Option<Instant>,
    before: u64,
    printed: Option<Instant>,
}

impl Steps {
    pub fn new(stage: Stage, before: u64, total: u64) -> Self {
        let mut steps = Self { stage, total, start: None, before, printed: None };
        steps.show(before);
        steps
    }

    pub fn show(&mut self, done: u64) {
        if self.start.is_none() && done > self.before {
            (self.start, self.before) = (Some(Instant::now()), done);
        }
        if self.printed.is_none_or(|p| p.elapsed() > Duration::from_millis(500)) || done == self.total {
            let seconds = self.start.map_or(0.0, |s| s.elapsed().as_secs_f64());
            let here = done.saturating_sub(self.before);
            let known = seconds > 5.0 && here > 0;
            let seconds_left = known.then(|| (seconds / here as f64 * self.total.saturating_sub(done) as f64) as u64);
            print(&Progress::Step { stage: self.stage, done, total: self.total, seconds_left });
            self.printed = Some(Instant::now());
        }
    }
}
