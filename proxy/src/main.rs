//! Sits between KWin and an unmodified input method and adds dictation text to the active text
//! field.
//!
//! KWin starts this program as its input method. It starts the real one on a private socket of its
//! own, forwards the Wayland protocol, and listens on `$XDG_RUNTIME_DIR/sorime.sock` for lines
//! `P<interim>` and `C<final>`. Text that finds no text field waits for the next one. If there is
//! none until the client shuts down its side of the connection, the text is sent back. The line `R`
//! restarts the proxy with the input method that is configured now.
//!
//! The line `A` asks for acknowledgements: it is answered with `A`, and so is every later final text
//! once it is in a text field. A client sends the texts without an answer again after a crash.

mod align;
mod overlay;

use sorime::{
    config::{self, Config},
    i18n::{self, trf},
    input_method::{self, InputMethod},
    text,
};
use overlay::Overlay;
use std::{
    cell::RefCell,
    env,
    error::Error,
    fs,
    io::{ErrorKind, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::Path,
    process::Command,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};
use wl_proxy::{
    baseline::Baseline,
    client::ClientHandler,
    global_mapper::GlobalMapper,
    object::{Object, ObjectRcUtils},
    protocols::{
        ObjectInterface,
        input_method_unstable_v1::{
            zwp_input_method_context_v1::{ZwpInputMethodContextV1, ZwpInputMethodContextV1Handler},
            zwp_input_method_v1::{ZwpInputMethodV1, ZwpInputMethodV1Handler},
        },
        wayland::{
            wl_callback::{WlCallback, WlCallbackHandler},
            wl_display::{WlDisplay, WlDisplayHandler},
            wl_keyboard::{WlKeyboard, WlKeyboardHandler, WlKeyboardKeyState},
            wl_registry::{WlRegistry, WlRegistryHandler},
        },
    },
    state::State,
};

/// Longer than any segment. A client that sends more without a newline is broken.
const MAX_LINE: usize = 64 * 1024;
/// How long a predecessor that KWin has just stopped may take to exit.
const TAKEOVER: Duration = Duration::from_secs(3);
/// How long typing may wait for a client that takes its text back.
const RETURN_LIMIT: Duration = Duration::from_millis(200);

/// Values of the text-input protocol. Terminals set the hint for sensitive data, which is no reason
/// to refuse text.
const HINT_HIDDEN_TEXT: u32 = 0x40;
const PURPOSE_PASSWORD: u32 = 8;

type Shared = Rc<RefCell<Overlay>>;

struct Display(Shared);

impl WlDisplayHandler for Display {
    fn handle_get_registry(&mut self, slf: &Rc<WlDisplay>, registry: &Rc<WlRegistry>) {
        registry.set_handler(Registry { overlay: self.0.clone(), globals: GlobalMapper::default() });
        slf.send_get_registry(registry);
    }
}

struct Registry {
    overlay: Shared,
    globals: GlobalMapper,
}

impl WlRegistryHandler for Registry {
    fn handle_global(&mut self, slf: &Rc<WlRegistry>, name: u32, interface: ObjectInterface, version: u32) {
        self.globals.forward_global(slf, name, interface, version);
    }

    fn handle_global_remove(&mut self, slf: &Rc<WlRegistry>, name: u32) {
        self.globals.forward_global_remove(slf, name);
    }

    fn handle_bind(&mut self, slf: &Rc<WlRegistry>, name: u32, id: Rc<dyn Object>) {
        if let Some(im) = id.try_downcast::<ZwpInputMethodV1>() {
            im.set_handler(Method(self.overlay.clone()));
        }
        self.globals.forward_bind(slf, name, &id);
    }
}

struct Method(Shared);

impl ZwpInputMethodV1Handler for Method {
    fn handle_activate(&mut self, slf: &Rc<ZwpInputMethodV1>, id: &Rc<ZwpInputMethodContextV1>) {
        id.set_handler(Context(self.0.clone()));
        slf.send_activate(id);
        self.0.borrow_mut().activate(id.clone());
    }

    fn handle_deactivate(&mut self, slf: &Rc<ZwpInputMethodV1>, context: &Rc<ZwpInputMethodContextV1>) {
        self.0.borrow_mut().deactivate();
        slf.send_deactivate(context);
    }
}

struct Context(Shared);

impl ZwpInputMethodContextV1Handler for Context {
    fn handle_commit_string(&mut self, slf: &Rc<ZwpInputMethodContextV1>, serial: u32, text: &str) {
        self.0.borrow_mut().im_commit(&**slf, serial, text);
    }

    fn handle_preedit_string(&mut self, slf: &Rc<ZwpInputMethodContextV1>, serial: u32, text: &str, commit: &str) {
        self.0.borrow_mut().im_preedit(&**slf, serial, text, commit);
    }

    fn handle_preedit_styling(&mut self, slf: &Rc<ZwpInputMethodContextV1>, index: u32, length: u32, style: u32) {
        if self.0.borrow().im_owns_preedit() {
            slf.send_preedit_styling(index, length, style);
        }
    }

    fn handle_preedit_cursor(&mut self, slf: &Rc<ZwpInputMethodContextV1>, index: i32) {
        if self.0.borrow().im_owns_preedit() {
            slf.send_preedit_cursor(index);
        }
    }

    fn handle_key(&mut self, slf: &Rc<ZwpInputMethodContextV1>, serial: u32, time: u32, key: u32, state: u32) {
        self.0.borrow_mut().key_from_im(key, state != WlKeyboardKeyState::RELEASED.0);
        slf.send_key(serial, time, key, state);
    }

    fn handle_grab_keyboard(&mut self, slf: &Rc<ZwpInputMethodContextV1>, keyboard: &Rc<WlKeyboard>) {
        keyboard.set_handler(Keyboard(self.0.clone()));
        slf.send_grab_keyboard(keyboard);
    }

    fn handle_reset(&mut self, slf: &Rc<ZwpInputMethodContextV1>) {
        self.0.borrow_mut().reset();
        slf.send_reset();
    }

    fn handle_surrounding_text(&mut self, slf: &Rc<ZwpInputMethodContextV1>, text: &str, cursor: u32, anchor: u32) {
        slf.send_surrounding_text(text, cursor, anchor);
        self.0.borrow_mut().surrounding_text(text, cursor, anchor);
    }

    fn handle_content_type(&mut self, slf: &Rc<ZwpInputMethodContextV1>, hint: u32, purpose: u32) {
        slf.send_content_type(hint, purpose);
        self.0.borrow_mut().set_secret(hint & HINT_HIDDEN_TEXT != 0 || purpose == PURPOSE_PASSWORD);
    }

    fn handle_preferred_language(&mut self, slf: &Rc<ZwpInputMethodContextV1>, language: &str) {
        slf.send_preferred_language(language);
        self.0.borrow_mut().preferred_language();
    }

    fn handle_commit_state(&mut self, slf: &Rc<ZwpInputMethodContextV1>, serial: u32) {
        slf.send_commit_state(serial);
        self.0.borrow_mut().commit_state(serial);
    }
}

struct Keyboard(Shared);

impl WlKeyboardHandler for Keyboard {
    fn handle_key(&mut self, slf: &Rc<WlKeyboard>, serial: u32, time: u32, key: u32, state: WlKeyboardKeyState) {
        self.0.borrow_mut().key_to_im(key, state != WlKeyboardKeyState::RELEASED);
        slf.send_key(serial, time, key, state);
    }
}

/// KWin has handled all messages up to this one.
struct Arrival(Shared, u64);

impl WlCallbackHandler for Arrival {
    fn handle_done(&mut self, _: &Rc<WlCallback>, _: u32) {
        self.0.borrow_mut().arrived(self.1);
    }
}

struct Connection;

impl ClientHandler for Connection {
    fn disconnected(self: Box<Self>) {
        die("the input method disconnected");
    }
}

/// KWin restarts an input method only if a signal ended it. SIGKILL leaves no core dump.
fn die(reason: &str) -> ! {
    log::error!("{reason}");
    unsafe {
        libc::kill(libc::getpid(), libc::SIGKILL);
    }
    unreachable!()
}

/// Whether a kime-xim serves the X server of this session.
fn xim_is_running() -> bool {
    let Some(display) = env::var_os("DISPLAY") else { return true };
    let display = [b"DISPLAY=", display.as_encoded_bytes()].concat();
    fs::read_dir("/proc").into_iter().flatten().flatten().any(|process| {
        let path = process.path();
        fs::read(path.join("comm")).is_ok_and(|name| name == b"kime-xim\n")
            && fs::read(path.join("environ")).is_ok_and(|env| env.split(|b| *b == 0).any(|v| v == display))
    })
}

/// Starts what KWin would start, on `socket` instead of a socket of KWin.
fn start(method: &InputMethod, socket: OwnedFd) -> std::io::Result<()> {
    let mut command = if method.is_kime() {
        start_kime_daemon()?;
        // Started directly because the daemon would keep the socket open after kime-wayland dies.
        Command::new("kime-wayland")
    } else {
        let mut shell = Command::new("sh");
        shell.arg("-c").arg(format!("exec {}", method.exec));
        shell
    };
    unsafe {
        libc::fcntl(socket.as_raw_fd(), libc::F_SETFD, 0);
    }
    command.env("WAYLAND_SOCKET", socket.as_raw_fd().to_string()).spawn()?;
    Ok(())
}

fn start_kime_daemon() -> std::io::Result<()> {
    // The daemon runs the XIM server and the indicator. It detaches itself and refuses to start
    // twice. Its own kime-wayland finds no input method global on the public socket and exits.
    let mut daemon = Command::new("kime");
    if !xim_is_running() {
        // A daemon outlives its kime-xim when the X server dies, and never restarts it. With
        // WAYLAND_SOCKET set kime replaces a running daemon. The value itself is of no use.
        daemon.env("WAYLAND_SOCKET", "none");
    }
    daemon.status().map(drop)
}

struct Dictation {
    stream: UnixStream,
    buffer: Vec<u8>,
    acknowledges: bool,
    /// Lines that were not answered yet.
    open: usize,
    /// The client says nothing more and waits for the rest of the answers.
    ended: bool,
}

impl Dictation {
    /// Returns whether the client is still connected.
    fn read(&mut self, overlay: &Shared) -> bool {
        let mut chunk = [0; 4096];
        match self.stream.read(&mut chunk) {
            Ok(0) => return false,
            Ok(n) => self.buffer.extend_from_slice(&chunk[..n]),
            Err(e) => return e.kind() == ErrorKind::WouldBlock,
        }
        while let Some(end) = self.buffer.iter().position(|b| *b == b'\n') {
            let line = String::from_utf8_lossy(&self.buffer[..end]);
            if let Some(text) = line.strip_prefix('P') {
                overlay.borrow_mut().interim(&text::line(text));
            } else if let Some(text) = line.strip_prefix('C') {
                overlay.borrow_mut().finish(&text::line(text));
                self.open += 1;
            } else if line == "A" {
                self.acknowledges = true;
                self.open = 1;
            } else if line == "R" {
                die("restarting on request");
            }
            self.buffer.drain(..=end);
        }
        self.buffer.len() <= MAX_LINE
    }

    fn acknowledge(&mut self, overlay: &Shared) {
        if self.open > 0 && overlay.borrow().is_settled() {
            let lines = "A\n".repeat(std::mem::take(&mut self.open));
            if self.acknowledges {
                let _ = self.stream.write_all(lines.as_bytes());
            }
        }
    }
}

/// Does not wait: at login the desktop may not show notifications yet.
fn warn(message: &str) {
    log::warn!("{message}");
    let child = Command::new("notify-send").args(["-a", "Sorime", "-i", "audio-input-microphone", "-u", "critical", "Sorime", message]).spawn();
    if let Ok(mut child) = child {
        thread::spawn(move || child.wait());
    }
}

fn poll_fd(fd: i32) -> libc::pollfd {
    libc::pollfd { fd, events: libc::POLLIN, revents: 0 }
}

fn lock(path: &Path) -> std::io::Result<Option<fs::File>> {
    let file = fs::File::create(path)?;
    let deadline = Instant::now() + TAKEOVER;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(fs::TryLockError::Error(e)) => return Err(e),
            Err(fs::TryLockError::WouldBlock) if Instant::now() >= deadline => return Ok(None),
            Err(fs::TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    let runtime = Path::new(&runtime);
    let Some(_lock) = lock(&runtime.join("sorime-proxy.lock"))? else {
        eprintln!("sorime-proxy is already running");
        std::process::exit(1);
    };
    let chosen = Config::load(&config::path()).unwrap_or_else(|e| {
        // Typing has to work even if the file is broken.
        log::error!("{e}");
        Config::default()
    });
    let installed = input_method::installed();
    let Some(method) = input_method::select(&installed, chosen.input_method.as_deref()) else {
        // KWin would try again after a signal, to no avail.
        eprintln!("sorime-proxy: no input method is installed");
        std::process::exit(1);
    };
    log::info!("starting {}", method.id);
    if let Some(id) = chosen.input_method.filter(|id| *id != method.id) {
        warn(&trf(&trf("The chosen input method {} is not installed. {} is used instead.", id), &method.name));
    }

    let path = runtime.join("sorime.sock");
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;

    let state = State::builder(Baseline::ALL_OF_THEM).build()?;
    let overlay = Rc::new(RefCell::new(Overlay::new()));
    let (client, socket) = state.connect()?;
    client.set_handler(Connection);
    client.display().set_handler(Display(overlay.clone()));
    start(method, socket)?;

    let display = state.display();
    let mut dictation: Option<Dictation> = None;
    loop {
        let deadline = overlay.borrow().deadline();
        let timeout = deadline.map_or(-1, |d| d.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000) as i32);
        state.before_poll()?;
        // A negative fd is ignored by poll. The next client waits until the last one is gone.
        let ended = dictation.as_ref().is_some_and(|d| d.ended);
        let mut fds = [
            poll_fd(state.poll_fd().as_raw_fd()),
            poll_fd(if ended { -1 } else { listener.as_raw_fd() }),
            poll_fd(dictation.as_ref().filter(|d| !d.ended).map_or(-1, |d| d.stream.as_raw_fd())),
        ];
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // Keys first, so that dictation never overtakes typing that is already here.
        if fds[0].revents != 0 {
            state.dispatch_available()?;
        }
        if fds[2].revents != 0
            && let Some(d) = &mut dictation
            && !d.read(&overlay)
        {
            overlay.borrow_mut().hangup();
            d.ended = true;
        }
        if fds[1].revents != 0
            // Typing has to go on whatever happens here.
            && let Ok((mut stream, _)) = listener.accept()
        {
            // A second client is turned away, so that it cannot cut off the first.
            if dictation.is_none() {
                let _ = stream.set_nonblocking(true);
                dictation = Some(Dictation { stream, buffer: Vec::new(), acknowledges: false, open: 0, ended: false });
            } else {
                let _ = stream.write_all(b"busy");
            }
        }
        let expired = overlay.borrow().deadline().is_some_and(|d| d <= Instant::now());
        if expired {
            overlay.borrow_mut().update();
        }
        if let Some(number) = overlay.borrow_mut().ask() {
            display.new_send_sync().set_handler(Arrival(overlay.clone(), number));
        }
        if let Some(d) = &mut dictation {
            let undelivered = if d.ended { overlay.borrow_mut().undelivered() } else { None };
            d.acknowledge(&overlay);
            if let Some(text) = undelivered {
                // It may be longer than the buffer of the socket.
                let _ = d.stream.set_nonblocking(false).and_then(|()| d.stream.set_write_timeout(Some(RETURN_LIMIT)));
                let _ = d.stream.write_all(text.as_bytes());
                dictation = None;
            }
        }
    }
}

fn main() {
    env_logger::init();
    i18n::init();
    if let Err(e) = run() {
        die(&e.to_string());
    }
}
