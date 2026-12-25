"""Private KWin sessions, and what a user does in them."""

import json
import os
import shutil
import signal
import socket
import subprocess
import threading
import time
from pathlib import Path

HERE = Path(__file__).parent
ROOT = Path("/tmp/e2e")
PROXY = Path(os.environ["CARGO_TARGET_DIR"], "release/sorime-proxy")
STOCK = "/usr/share/applications/fcitx5-wayland-launcher.desktop"

LATIN, HANGUL, ANTHY = "keyboard-us", "hangul", "anthy"

# Codes of linux/input-event-codes.h for a US keyboard.
KEYS = {c: code for row, first in (("1234567890", 2), ("qwertyuiop", 16), ("asdfghjkl", 30), ("zxcvbnm,.", 44))
        for code, c in enumerate(row, first)}
KEYS |= {" ": 57, "\n": 28}
BACKSPACE, TAB, CTRL, SHIFT, SPACE, HOME, LEFT, RIGHT, END = 14, 15, 29, 42, 57, 102, 105, 106, 107


def until(condition, what, timeout=15):
    """Waits for a condition and returns its value."""
    deadline = time.monotonic() + timeout
    while not (value := condition()):
        assert time.monotonic() < deadline, f"timeout: {what() if callable(what) else what}"
        time.sleep(0.005)
    return value


class Session:
    """KWin with its own home, runtime directory and session bus.

    `config` is the content of sorime.toml. Without `proxy` KWin starts the input method itself.
    `methods` are more input methods to install: desktop file name -> command.
    """

    count = 0

    def __init__(self, *, proxy=True, config=None, methods={}, env={}):
        Session.count += 1
        self.dir = ROOT / str(Session.count)
        self.home, self.runtime = self.dir / "home", self.dir / "run"
        shutil.rmtree(self.dir, ignore_errors=True)
        settings, applications = self.home / ".config", self.home / ".local/share/applications"
        for d in (settings / "fcitx5", applications, self.runtime):
            d.mkdir(parents=True)
        self.runtime.chmod(0o700)

        for name, command in {"sorime-proxy.desktop": PROXY, **methods}.items():
            (applications / name).write_text(
                f"[Desktop Entry]\nType=Application\nName={name}\nExec={command}\nX-KDE-Wayland-VirtualKeyboard=true\n")
        method = applications / "sorime-proxy.desktop" if proxy else STOCK
        (settings / "kwinrc").write_text(f"[Wayland]\nInputMethod={method}\nVirtualKeyboardEnabled=true\n")
        engines = "".join(f"[Groups/0/Items/{i}]\nName={n}\nLayout=\n" for i, n in enumerate((LATIN, HANGUL, ANTHY)))
        (settings / "fcitx5/profile").write_text(
            f"[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM={HANGUL}\n{engines}[GroupOrder]\n0=Default\n")
        (settings / "fcitx5/config").write_text("[Behavior]\nShareInputState=All\n")
        if config is not None:
            (settings / "sorime.toml").write_text(config)

        self.env = {
            "PATH": os.environ["PATH"], "LANG": "C.UTF-8", "HOME": str(self.home), "XDG_RUNTIME_DIR": str(self.runtime),
            "XDG_SESSION_TYPE": "wayland", "XDG_CURRENT_DESKTOP": "KDE", "KWIN_COMPOSE": "Q", "RUST_LOG": "info",
            "DBUS_SESSION_BUS_ADDRESS": f"unix:path={self.runtime}/bus", **env,
        }

    def __enter__(self):
        try:
            self.run("dbus-daemon", "--session", "--nopidfile", "--address=" + self.env["DBUS_SESSION_BUS_ADDRESS"])
            until((self.runtime / "bus").exists, "session bus")
            self.run("kwin_wayland", "--virtual", "--no-lockscreen", "--width", "1000", "--height", "700", "--socket", "wayland-e2e")
            until((self.runtime / "wayland-e2e").exists, "KWin")
            self.env |= {"WAYLAND_DISPLAY": "wayland-e2e", "QT_QPA_PLATFORM": "wayland"}
            until(lambda: "org.kde.KWin" in self.call("org.freedesktop.DBus", "/", "org.freedesktop.DBus.ListNames"), "KWin on the bus")
            self.injector = self.run("ei-inject", stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
            assert self.injector.stdout.readline() == "ready\n", "no input injection"
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *_):
        # Input methods detach themselves, but they keep the environment.
        for pid in self.processes():
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

    def run(self, *command, **options):
        with open(self.dir / f"{Path(command[0]).name}.log", "ab") as log:
            return subprocess.Popen(command, env=self.env, cwd=self.home, stderr=log, **{"stdout": log, **options})

    def call(self, service, path, method, *args):
        command = ["gdbus", "call", "--session", "--dest", service, "--object-path", path, "--method", method, *args]
        return subprocess.run(command, env=self.env, capture_output=True, text=True).stdout

    def processes(self, name=None):
        found = []
        for p in Path("/proc").glob("[0-9]*"):
            try:
                if (name is None or (p / "comm").read_text().strip() == name) \
                        and f"XDG_RUNTIME_DIR={self.runtime}".encode() in (p / "environ").read_bytes().split(b"\0"):
                    found.append(int(p.name))
            except OSError:
                pass
        return found

    def activate(self, title):
        """Brings a window to the front, as a task bar does."""
        script = self.dir / "activate.js"
        script.write_text(f"for (const w of workspace.windowList()) if (w.caption.startsWith('{title}')) workspace.activeWindow = w;")
        self.call("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.unloadScript", "activate")
        number = self.call("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.loadScript", str(script), "activate")
        self.call("org.kde.KWin", f"/Scripting/Script{number.strip('(),\n')}", "org.kde.kwin.Script.run")

    def engine(self, name):
        """Waits until the input method serves a text field, and switches its engine."""
        controller = lambda method, *args: self.call(
            "org.fcitx.Fcitx5", "/controller", f"org.fcitx.Fcitx.Controller1.{method}", *args)

        def switched():
            # Before that, keys go to the text field directly.
            if "focus:1" not in controller("DebugInfo"):
                return False
            controller("SetCurrentIM", name)
            return name in controller("CurrentInputMethod")
        until(switched, f"input method {name}")

    def inject(self, line):
        self.injector.stdin.write(line + "\n")
        assert self.injector.stdout.readline() == ".\n", "KWin is gone"

    def press(self, *keys, gap=0.01):
        """Presses the keys together."""
        for key in keys:
            self.inject(f"k {key} 1")
        for key in reversed(keys):
            self.inject(f"k {key} 0")
        time.sleep(gap)

    def type(self, text, gap=0.01):
        for c in text:
            self.press(*([SHIFT] if c.isupper() else []), KEYS[c.lower()], gap=gap)

    def click(self, x, y):
        for line in (f"m {x} {y}", "b 1", "b 0"):
            self.inject(line)


class App:
    """The window of app.py or app_gtk.py."""

    def __init__(self, session, title="A", text="", program="app.py"):
        self.session, self.title = session, title
        self.state = None
        process = session.run("python", HERE / program, title, text, stdout=subprocess.PIPE, text=True)
        threading.Thread(target=self._read, args=[process.stdout], daemon=True).start()
        self.until(lambda: self.state and self.state["focus"] == 0, "focus")

    def activate(self):
        self.session.activate(self.title)
        self.until(lambda: self.state["focus"] is not None, "focus")

    def _read(self, lines):
        for line in lines:
            self.state = json.loads(line)

    def until(self, condition, what, timeout=15):
        return until(condition, lambda: f"{what}, window {self.title}: {self.state}", timeout)

    def text(self, field=0):
        return self.state["text"][field]

    def expect(self, text, field=0, interim=""):
        self.until(lambda: (self.text(field), self.state["interim"][field]) == (text, interim), f"expected {text!r} + {interim!r}")

    def settled(self, quiet=0.4):
        """Waits until nothing changes any more, for results that are not known in advance."""
        last, since = self.state, time.monotonic()
        while time.monotonic() - since < quiet:
            time.sleep(0.01)
            if self.state is not last:
                last, since = self.state, time.monotonic()
        return last["text"]

    def clear(self, field):
        self.focus(field)
        self.session.engine(LATIN)

        def cleared():
            self.session.press(CTRL, KEYS["a"])
            self.session.press(BACKSPACE, gap=0.1)
            return self.text(field) == ""
        # Very rarely KWin drops a key right after a change of the focus, with and without the proxy.
        self.until(cleared, f"empty field {field}")

    def focus(self, field):
        self.session.click(*self.state["centers"][field])
        self.until(lambda: self.state["focus"] == field, f"focus on field {field}")


class Dictation:
    """Stands in for the program that listens."""

    def __init__(self, session):
        self.acknowledged = 0

        def connected():
            self.socket = socket.socket(socket.AF_UNIX)
            try:
                self.socket.connect(str(session.runtime / "sorime.sock"))
                return True
            except OSError:
                return False
        until(connected, "socket of the proxy")

    def interim(self, text):
        self.socket.sendall(f"P{text}\n".encode())

    def final(self, text):
        self.socket.sendall(f"C{text}\n".encode())

    def ask(self):
        """Asks for acknowledgements. The first one answers this."""
        self.socket.sendall(b"A\n")

    def answers(self):
        """Number of acknowledgements so far."""
        try:
            received = self.socket.recv(4096, socket.MSG_DONTWAIT)
        except BlockingIOError:
            return self.acknowledged
        if not received:
            raise ConnectionError("the proxy is gone")
        assert received == b"A\n" * (len(received) // 2), received
        self.acknowledged += len(received) // 2
        return self.acknowledged

    def finish(self):
        """Ends the dictation. Returns the text that found no text field."""
        self.socket.shutdown(socket.SHUT_WR)
        self.socket.settimeout(10)
        back = b""
        while chunk := self.socket.recv(4096):
            back += chunk
        return back.decode()
