//! Finds the input method that runs behind the proxy.
//!
//! KWin offers every desktop file with `X-KDE-Wayland-VirtualKeyboard=true` as an input method. The
//! proxy takes the place of one of them and has to start it itself.

use crate::{config, i18n::trf};
use std::{
    collections::HashSet,
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Desktop file of the proxy itself.
pub const PROXY: &str = "sorime-proxy.desktop";

/// Daemons whose presence tells which input method is in use, and what their desktop files are
/// called.
const DAEMONS: [(&str, &str); 3] = [("kime", "kime"), ("fcitx5", "fcitx"), ("ibus-daemon", "ibus")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputMethod {
    /// Name of the desktop file.
    pub id: String,
    pub name: String,
    pub exec: String,
}

/// Value of a key in the main group of a desktop file.
fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let entry = text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
    entry.filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim())
}

fn is_hidden(text: &str) -> bool {
    field(text, "Hidden") == Some("true")
}

impl InputMethod {
    /// Reads a desktop file. None: it is no input method, or it is hidden.
    fn parse(id: &str, text: &str, language: &str) -> Option<Self> {
        if field(text, "X-KDE-Wayland-VirtualKeyboard") != Some("true") || is_hidden(text) {
            return None;
        }
        let name = field(text, &format!("Name[{language}]")).or_else(|| field(text, "Name")).unwrap_or(id);
        Some(Self { id: id.into(), name: name.into(), exec: field(text, "Exec")?.into() })
    }

    fn matches(&self, name: &str) -> bool {
        self.id.to_ascii_lowercase().contains(&name.to_ascii_lowercase())
    }

    pub fn is_kime(&self) -> bool {
        self.id == "kime.desktop"
    }
}

fn data_dirs() -> Vec<PathBuf> {
    let set = |name| env::var_os(name).filter(|v| !v.is_empty());
    let home = set("XDG_DATA_HOME").map_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share"), PathBuf::from);
    let system = set("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    [home].into_iter().chain(env::split_paths(&system)).map(|d| d.join("applications")).collect()
}

/// All installed input methods except the proxy. On-screen keyboards come last.
pub fn installed() -> Vec<InputMethod> {
    installed_in(&data_dirs())
}

fn installed_in(dirs: &[PathBuf]) -> Vec<InputMethod> {
    let language = env::var("LANG").unwrap_or_default();
    let language = language.split(['_', '.']).next().unwrap_or_default();
    let mut seen = HashSet::from([PROXY.to_owned()]);
    let mut found = Vec::new();
    for file in dirs.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten() {
        let Ok(id) = file.file_name().into_string() else { continue };
        if !id.ends_with(".desktop") || seen.contains(&id) {
            continue;
        }
        let Ok(text) = fs::read_to_string(file.path()) else { continue };
        let method = InputMethod::parse(&id, &text, language);
        // A file in an earlier directory replaces one of the same name, even if it is hidden. An
        // old copy of a launcher that is no input method does not: KWin starts input methods by path.
        if method.is_some() || is_hidden(&text) {
            seen.insert(id);
        }
        found.extend(method);
    }
    found.sort_by_cached_key(|m| (m.matches("keyboard"), m.id.clone()));
    found
}

/// Desktop file name of the input method KWin starts.
pub fn current() -> Option<String> {
    let output = Command::new("kreadconfig6").args(["--file", "kwinrc", "--group", "Wayland", "--key", "InputMethod"]).output().ok()?;
    let path = String::from_utf8(output.stdout).ok()?;
    Some(Path::new(path.trim()).file_name()?.to_str()?.to_owned())
}

fn previous_path() -> PathBuf {
    config::path().with_file_name("sorime.previous-input-method")
}

/// Makes KWin start the proxy, and remembers what it started before.
pub fn activate_proxy() -> Result<(), String> {
    let file = data_dirs().into_iter().map(|d| d.join(PROXY)).find(|f| f.exists()).ok_or_else(|| trf("{} is not installed.", PROXY))?;
    if let Some(id) = current().filter(|id| id != PROXY) {
        fs::write(previous_path(), id).map_err(|e| e.to_string())?;
    }
    let status = Command::new("kwriteconfig6").args(["--notify", "--file", "kwinrc", "--group", "Wayland", "--key", "InputMethod"]).arg(file).status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("kwriteconfig6: {s}")),
        Err(e) => Err(format!("kwriteconfig6: {e}")),
    }
}

/// Names of input methods in the variables that toolkits read, most specific first.
fn hints(var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut names: Vec<_> = var("XMODIFIERS").iter().filter_map(|v| v.strip_prefix("@im=")).map(str::to_owned).collect();
    for name in ["QT_IM_MODULES", "QT_IM_MODULE", "GTK_IM_MODULE"] {
        names.extend(var(name).unwrap_or_default().split([';', ':']).map(str::to_owned));
    }
    // Names of protocols, not of input methods.
    names.retain(|n| !matches!(n.as_str(), "" | "wayland" | "xim" | "none" | "simple" | "compose"));
    names
}

fn running() -> Vec<String> {
    let processes = fs::read_dir("/proc").into_iter().flatten().flatten();
    let names: HashSet<_> = processes.filter_map(|p| fs::read_to_string(p.path().join("comm")).ok()).collect();
    DAEMONS.iter().filter(|(daemon, _)| names.contains(&format!("{daemon}\n"))).map(|(_, name)| (*name).to_owned()).collect()
}

/// The input method in use before the proxy, as far as it can be told.
pub fn detect(installed: &[InputMethod]) -> Option<&InputMethod> {
    let previous = fs::read_to_string(previous_path()).ok();
    choose(installed, previous.as_deref(), || hints(|n| env::var(n).ok()).into_iter().chain(running()))
}

fn choose<'a, I: IntoIterator<Item = String>>(
    installed: &'a [InputMethod],
    previous: Option<&str>,
    names: impl FnOnce() -> I,
) -> Option<&'a InputMethod> {
    let previous = previous.and_then(|id| installed.iter().find(|m| m.id == id.trim()));
    previous.or_else(|| names().into_iter().find_map(|n| installed.iter().find(|m| m.matches(&n)))).or_else(|| installed.first())
}

/// The chosen input method, or the detected one if none is chosen or the chosen one is gone.
pub fn select<'a>(installed: &'a [InputMethod], chosen: Option<&str>) -> Option<&'a InputMethod> {
    chosen.and_then(|id| installed.iter().find(|m| m.id == id)).or_else(|| detect(installed))
}

/// Asks a running proxy to start over with the input method that is configured now. KWin starts it
/// again at once. Without a running proxy there is nothing to do.
pub fn restart_proxy() -> io::Result<()> {
    let socket = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join("sorime.sock");
    match std::os::unix::net::UnixStream::connect(socket) {
        Ok(mut stream) => {
            io::Write::write_all(&mut stream, b"R\n")?;
            // The proxy answers only to turn a client away.
            match io::Read::read(&mut stream, &mut [0]) {
                Ok(1..) => Err(io::ErrorKind::ResourceBusy.into()),
                _ => Ok(()),
            }
        }
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIME: &str = "kime.desktop";
    const FCITX: &str = "fcitx5-wayland-launcher.desktop";
    const IBUS: &str = "org.freedesktop.IBus.Panel.Wayland.Gtk3.desktop";

    fn methods(ids: &[&str]) -> Vec<InputMethod> {
        ids.iter().map(|id| InputMethod { id: (*id).into(), name: String::new(), exec: String::new() }).collect()
    }

    fn env_hints(vars: &[(&str, &str)]) -> Vec<String> {
        hints(|n| vars.iter().find(|(k, _)| *k == n).map(|(_, v)| (*v).to_owned()))
    }

    #[test]
    fn inv05_detection_order() {
        let all = methods(&[FCITX, KIME, IBUS]);
        let pick = |previous, names: Vec<String>| choose(&all, previous, || names).unwrap().id.clone();
        assert_eq!(pick(Some("kime.desktop\n"), vec!["fcitx".into()]), KIME);
        // The remembered one was uninstalled.
        assert_eq!(pick(Some("gone.desktop"), vec!["ibus".into(), "kime".into()]), IBUS);
        assert_eq!(pick(None, vec!["unknown".into(), "kime".into()]), KIME);
        assert_eq!(pick(None, vec![]), FCITX);
        assert!(choose(&[], Some(KIME), || ["kime".to_owned()]).is_none());
    }

    #[test]
    fn inv05_variables_name_input_methods_not_protocols() {
        assert_eq!(env_hints(&[("QT_IM_MODULES", "wayland;kime"), ("XMODIFIERS", "@im=fcitx")]), ["fcitx", "kime"]);
        // "wayland" is part of the names of fcitx5 and IBus.
        assert!(env_hints(&[("QT_IM_MODULE", "wayland"), ("GTK_IM_MODULE", "xim")]).is_empty());
    }

    #[test]
    fn inv05_desktop_files() {
        let text = "# c\n[Desktop Entry]\nName=N\nName[ko]=한글\nExec=/usr/bin/x --reopen\nX-KDE-Wayland-VirtualKeyboard=true\n[Desktop Action a]\nExec=no\n";
        let method = InputMethod::parse("x.desktop", text, "ko").unwrap();
        assert_eq!((method.name.as_str(), method.exec.as_str()), ("한글", "/usr/bin/x --reopen"));
        assert_eq!(InputMethod::parse("x.desktop", text, "de").unwrap().name, "N");
        assert!(InputMethod::parse("x.desktop", &text.replace("=true", "=false"), "ko").is_none());
        assert!(InputMethod::parse("x.desktop", &text.replace("Name=N", "Hidden=true"), "ko").is_none());
    }

    #[test]
    fn inv05_user_files_replace_system_files() {
        let root = env::temp_dir().join(format!("sorime-test-{}", std::process::id()));
        let (user, system) = (root.join("user"), root.join("system"));
        let entry = |exec: &str, more: &str| format!("[Desktop Entry]\nExec={exec}\nX-KDE-Wayland-VirtualKeyboard=true\n{more}");
        for dir in [&user, &system] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(user.join(FCITX), entry("mine", "")).unwrap();
        fs::write(user.join(KIME), entry("kime", "Hidden=true\n")).unwrap();
        fs::write(user.join(PROXY), entry("proxy", "")).unwrap();
        fs::write(user.join(IBUS), "[Desktop Entry]\nExec=old launcher\n").unwrap();
        for id in [FCITX, KIME, IBUS, "a.keyboard.desktop"] {
            fs::write(system.join(id), entry("system", "")).unwrap();
        }
        let found = installed_in(&[user, system]);
        fs::remove_dir_all(root).unwrap();
        let found: Vec<_> = found.iter().map(|m| (m.id.as_str(), m.exec.as_str())).collect();
        assert_eq!(found, [(FCITX, "mine"), (IBUS, "system"), ("a.keyboard.desktop", "system")]);
    }
}
