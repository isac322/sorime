//! `~/.config/sorime.toml`, written by the settings application and read at every start.

use crate::i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};

/// The server refuses a longer list.
pub const MAX_VOCABULARY: usize = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sensitivity {
    #[default]
    Default,
    Low,
    High,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replacement {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub url: String,
    pub model: String,
    /// BCP-47 codes. Empty: detected by the server.
    pub languages: Vec<String>,
    /// Shell command that prints the API key.
    pub api_key_command: String,
    /// PipeWire source name. None: the default microphone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Silence that ends a segment. None: decided by the server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub silence_ms: Option<u32>,
    /// Speech needed before a segment begins. None: decided by the server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix_padding_ms: Option<u32>,
    pub start_sensitivity: Sensitivity,
    pub end_sensitivity: Sensitivity,
    /// Show text that may still change while speaking.
    pub interim: bool,
    pub notifications: bool,
    /// Keep the screen from locking during a dictation.
    pub keep_awake: bool,
    /// Desktop file name of the input method behind the proxy. None: detected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_method: Option<String>,
    pub vocabulary: Vec<String>,
    pub replacements: Vec<Replacement>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            url: "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent".into(),
            model: "gemini-3.5-transcribe-live".into(),
            languages: Vec::new(),
            api_key_command: String::new(),
            source: None,
            silence_ms: None,
            prefix_padding_ms: None,
            start_sensitivity: Sensitivity::Default,
            end_sensitivity: Sensitivity::Default,
            interim: true,
            notifications: true,
            keep_awake: true,
            input_method: None,
            vocabulary: Vec::new(),
            replacements: Vec::new(),
        }
    }
}

pub fn path() -> PathBuf {
    let dir = env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map(PathBuf::from);
    dir.unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config")).join("sorime.toml")
}

impl Config {
    /// A missing file means the defaults.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {}", path.display(), e.message())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Replaces the file in one step: a dictation may start at any moment.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        // Written through a symlink, as in a dotfiles repository.
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let text = toml::to_string(self).map_err(io::Error::other)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let new = path.with_extension("toml.new");
        let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
        io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()?;
        fs::rename(new, path)
    }

    pub fn api_key(&self) -> Result<String, String> {
        if self.api_key_command.trim().is_empty() {
            return Err(tr("The command that prints the API key is not set."));
        }
        let output = Command::new("sh").arg("-c").arg(&self.api_key_command).output().map_err(|e| e.to_string())?;
        let key = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !output.status.success() || key.is_empty() {
            let error = String::from_utf8_lossy(&output.stderr);
            return Err(trf("Could not read the API key. {}", error.trim()));
        }
        Ok(key)
    }

    /// Applies the replacement rules in order. Latin letters match in any case, and only as whole
    /// words. Korean particles directly behind a word do not prevent a match.
    pub fn replace(&self, text: &str) -> String {
        self.replacements.iter().filter(|r| !r.from.is_empty()).fold(text.to_owned(), |text, r| replace(&text, &r.from, &r.to))
    }
}

fn replace(text: &str, from: &str, to: &str) -> String {
    let word = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    let (bytes, needle) = (text.as_bytes(), from.as_bytes());
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while let Some(c) = text[pos..].chars().next() {
        let end = pos + needle.len();
        let found = bytes.get(pos..end).is_some_and(|b| b.eq_ignore_ascii_case(needle))
            && !(word(needle.first()) && pos > 0 && word(bytes.get(pos - 1)))
            && !(word(needle.last()) && word(bytes.get(end)));
        if found {
            out.push_str(to);
            pos = end;
        } else {
            out.push(c);
            pos += c.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_respects_words_and_particles() {
        assert_eq!(replace("깃허브에서 깃허브를", "깃허브", "GitHub"), "GitHub에서 GitHub를");
        assert_eq!(replace("git hub는 Git Hub", "git hub", "GitHub"), "GitHub는 GitHub");
        assert_eq!(replace("capital api APIs", "api", "API"), "capital API APIs");
        assert_eq!(replace("가나다", "나", ""), "가다");
    }

    #[test]
    fn replacement_does_not_repeat_on_its_own_output() {
        assert_eq!(replace("aa a", "a", "a a"), "aa a a");
    }

    #[test]
    fn old_file_and_round_trip() {
        let old = "url = \"wss://x\"\nmodel = \"m\"\nlanguages = [\"ko-KR\"]\napi_key_command = \"echo k\"\n";
        let mut config: Config = toml::from_str(old).unwrap();
        assert!(config.interim && config.vocabulary.is_empty() && config.source.is_none());
        config.silence_ms = Some(700);
        config.end_sensitivity = Sensitivity::Low;
        config.vocabulary = vec!["\"따옴표\" \\ 단어".into()];
        config.replacements = vec![Replacement { from: "깃허브".into(), to: "GitHub".into() }];
        assert_eq!(toml::from_str::<Config>(&toml::to_string(&config).unwrap()).unwrap(), config);
    }
}
