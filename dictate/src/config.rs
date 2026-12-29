//! `~/.config/sorime.toml`, written by the settings application and read at every start.

use crate::{
    catalog::{self, Kind, PROVIDERS, Provider},
    i18n::trf,
    languages, protocol, secret, text,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs, io,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};

/// The longest list that any provider accepts.
pub const MAX_VOCABULARY: usize = 1000;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Replacement {
    pub from: String,
    pub to: String,
}

/// Settings of one provider. They stay when another provider is chosen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    /// Empty: `Provider::default_model`. For local models also a path to a GGUF file.
    pub model: String,
    /// Empty: the server of the provider.
    pub base_url: String,
    /// Shell command that prints the API key. Empty: the key is in the keyring.
    pub api_key_command: String,
    /// Values of `catalog::Setting`.
    pub settings: toml::Table,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// None: the user has not chosen yet, and Sorime listens only when it is started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    /// Id in the catalog.
    pub provider: String,
    /// BCP-47 codes. Empty: detected.
    pub languages: Vec<String>,
    /// PipeWire source name. None: the default microphone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Show text that may still change while speaking.
    pub interim: bool,
    pub notifications: bool,
    /// The icon of `sorime-wake` blinks during a dictation.
    pub blink: bool,
    /// Keep the screen from locking during a dictation.
    pub keep_awake: bool,
    /// Desktop file name of the input method behind the proxy. None: detected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_method: Option<String>,
    pub vocabulary: Vec<String>,
    pub replacements: Vec<Replacement>,
    pub wake: Wake,
    pub providers: BTreeMap<String, ProviderConfig>,
}

/// What starts a dictation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The shortcut. The microphone is off otherwise.
    Button,
    /// A wake word, or the shortcut. `sorime-wake` listens all the time, and only on this computer.
    Wake,
}

/// Settings of the wake word mode. They stay when the other mode is chosen.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wake {
    /// Id of the chosen `wake::Entry`. Empty: none.
    pub word: String,
    /// A dictation that a wake word started ends after this much silence.
    pub silence_ms: usize,
}

impl Default for Wake {
    fn default() -> Self {
        Self { word: String::new(), silence_ms: 3000 }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: None,
            provider: PROVIDERS[0].id.into(),
            languages: Vec::new(),
            source: None,
            interim: true,
            notifications: true,
            blink: true,
            keep_awake: true,
            input_method: None,
            vocabulary: Vec::new(),
            replacements: Vec::new(),
            wake: Wake::default(),
            providers: BTreeMap::new(),
        }
    }
}

/// Version 0.1 knew only Gemini and had its settings at the top level.
fn migrate(table: &mut toml::Table) {
    const SETTINGS: [&str; 4] = ["silence_ms", "prefix_padding_ms", "start_sensitivity", "end_sensitivity"];
    if table.contains_key("provider") || table.contains_key("providers") {
        return;
    }
    let mut settings = toml::Table::new();
    for key in SETTINGS {
        if let Some(value) = table.remove(key).filter(|v| v.as_str() != Some("default")) {
            settings.insert(key.into(), value);
        }
    }
    let mut gemini = toml::Table::new();
    for (old, new) in [("url", "base_url"), ("model", "model"), ("api_key_command", "api_key_command")] {
        if let Some(value) = table.remove(old) {
            gemini.insert(new.into(), value);
        }
    }
    if let Some(toml::Value::String(url)) = gemini.get_mut("base_url") {
        let base = url.strip_suffix(protocol::GEMINI_PATH).unwrap_or(url).replacen("wss://", "https://", 1);
        *url = if base == PROVIDERS[0].base_url { String::new() } else { base };
    }
    gemini.insert("settings".into(), settings.into());
    let mut providers = toml::Table::new();
    providers.insert(PROVIDERS[0].id.into(), gemini.into());
    table.insert("providers".into(), providers.into());
}

/// A directory of the XDG specification, or else the one below the home directory.
pub fn directory(variable: &str, default: &str) -> PathBuf {
    let set = env::var_os(variable).filter(|d| !d.is_empty());
    set.map_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(default), PathBuf::from)
}

pub fn path() -> PathBuf {
    directory("XDG_CONFIG_HOME", ".config").join("sorime.toml")
}

pub fn runtime_file(name: &str) -> PathBuf {
    PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join(name)
}

impl Config {
    /// A missing file means the defaults.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| format!("{}: {}", path.display(), e.message())),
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

    fn parse(text: &str) -> Result<Self, toml::de::Error> {
        let mut table: toml::Table = toml::from_str(text)?;
        migrate(&mut table);
        table.try_into()
    }

    /// The chosen provider.
    fn provider(&self) -> Result<&'static Provider, String> {
        catalog::provider(&self.provider).ok_or_else(|| trf("Unknown provider: {}", &self.provider))
    }

    /// The part of the settings that the chosen model understands.
    pub fn session(&self) -> Result<Session, String> {
        let provider = self.provider()?;
        let own = self.providers.get(provider.id).cloned().unwrap_or_default();
        let or_default = |value: String, default: &str| match value.trim() {
            "" => default.to_owned(),
            value => value.to_owned(),
        };
        let model = or_default(own.model, provider.default_model(&self.languages));
        let mut settings = toml::Table::new();
        for s in provider.settings(&model) {
            match (own.settings.get(s.key), &s.kind) {
                (Some(value), _) => drop(settings.insert(s.key.into(), value.clone())),
                (None, Kind::Switch { default }) => drop(settings.insert(s.key.into(), (*default).into())),
                (None, _) => {}
            }
        }
        Ok(Session {
            base_url: or_default(own.base_url, provider.base_url),
            words: self.vocabulary.iter().take(provider.word_limit(&model)).cloned().collect(),
            languages: self.languages.clone(),
            interim: self.interim,
            provider,
            model,
            settings,
        })
    }

    /// Empty for local models and for servers of the user that need none.
    pub fn api_key(&self) -> Result<String, String> {
        let provider = self.provider()?;
        let own = self.providers.get(provider.id);
        let command = own.map_or("", |p| p.api_key_command.trim());
        if provider.is_local() {
            return Ok(String::new());
        }
        if command.is_empty() {
            return match secret::load(provider.id)? {
                Some(key) => Ok(key),
                None if own.is_some_and(|p| !p.base_url.trim().is_empty()) => Ok(String::new()),
                None => Err(trf("There is no API key for {}. Enter it in Sorime Settings.", provider.name)),
            };
        }
        let output = Command::new("sh").arg("-c").arg(command).output().map_err(|e| e.to_string())?;
        let key = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !output.status.success() || key.is_empty() {
            let error = String::from_utf8_lossy(&output.stderr);
            return Err(trf("Could not read the API key. {}", error.trim()));
        }
        Ok(key)
    }

    /// Applies the replacement rules in order, to whole words in any case.
    pub fn replace(&self, text: &str) -> String {
        self.replacements.iter().fold(text.to_owned(), |text, r| text::replace(&text, &r.from, &r.to))
    }
}

/// What a connection needs to know.
pub struct Session {
    pub provider: &'static Provider,
    pub model: String,
    pub base_url: String,
    pub languages: Vec<String>,
    pub words: Vec<String>,
    pub interim: bool,
    settings: toml::Table,
}

impl Session {
    pub fn text(&self, key: &str) -> Option<&str> {
        self.settings.get(key)?.as_str().map(str::trim).filter(|t| !t.is_empty())
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        let value = self.settings.get(key)?;
        value.as_float().or_else(|| value.as_integer().map(|i| i as f64))
    }

    pub fn integer(&self, key: &str) -> Option<i64> {
        self.number(key).map(|n| n.round() as i64)
    }

    pub fn flag(&self, key: &str) -> bool {
        self.settings.get(key).and_then(toml::Value::as_bool).unwrap_or(false)
    }

    /// ISO 639 codes of the languages that the model can recognize together.
    pub fn base_languages(&self) -> Vec<&str> {
        languages::usable(&self.model, &self.languages)
    }

    /// The model recognizes everything that the user speaks.
    pub fn knows_all_languages(&self) -> bool {
        let count = languages::count(&self.languages);
        self.base_languages().len() == count
    }

    /// The language, if the user speaks only one.
    pub fn only_language(&self) -> Option<&str> {
        match self.base_languages()[..] {
            [language] if self.knows_all_languages() => Some(language),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inv08_old_file_moves_to_gemini() {
        let old = "url = \"wss://proxy.example/gemini/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent\"\n\
                   model = \"m\"\nlanguages = [\"ko-KR\"]\napi_key_command = \"echo k\"\n\
                   silence_ms = 700\nstart_sensitivity = \"default\"\nend_sensitivity = \"low\"\n";
        let config = Config::parse(old).unwrap();
        assert_eq!(config.languages, ["ko-KR"]);
        let session = config.session().unwrap();
        assert_eq!((session.model.as_str(), session.base_url.as_str()), ("m", "https://proxy.example/gemini"));
        assert_eq!((session.integer("silence_ms"), session.text("end_sensitivity")), (Some(700), Some("low")));
        assert_eq!(session.text("start_sensitivity"), None);
        assert_eq!(config.api_key().unwrap(), "k");
        assert_eq!(Config::parse(&toml::to_string(&config).unwrap()).unwrap(), config);
    }

    #[test]
    fn inv08_unreadable_file_is_an_error_and_stays() {
        let path = env::temp_dir().join(format!("sorime-config-{}.toml", std::process::id()));
        fs::write(&path, "vocabulary = [\"a\"").unwrap();
        assert!(Config::load(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "vocabulary = [\"a\"");
        let config = Config { vocabulary: vec!["नमस्ते".into()], ..Config::default() };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn inv06_unknown_provider_is_refused_and_kept() {
        let text = "provider = \"future\"\n[providers.future]\nmodel = \"m\"\n";
        let config = Config::parse(text).unwrap();
        assert!(config.session().is_err() && config.api_key().is_err());
        assert_eq!(Config::parse(&toml::to_string(&config).unwrap()).unwrap(), config);
    }

    #[test]
    fn inv07_session_has_only_what_the_model_knows() {
        let text = "provider = \"deepgram\"\nvocabulary = [\"a\"]\n[providers.deepgram]\nmodel = \"flux-general-multi\"\n\
                    [providers.deepgram.settings]\nsilence_ms = 300\neot_threshold = 0.8\n";
        let mut config = Config::parse(text).unwrap();
        let session = config.session().unwrap();
        assert_eq!((session.number("silence_ms"), session.number("eot_threshold")), (None, Some(0.8)));
        assert_eq!(session.words, ["a"]);
        config.provider = catalog::LOCAL.into();
        config.providers.entry(catalog::LOCAL.into()).or_default().model = catalog::COHERE.into();
        assert!(config.session().unwrap().words.is_empty());
    }

    #[test]
    fn inv06_a_chosen_model_stays_when_the_languages_change() {
        let mut config = Config { provider: catalog::LOCAL.into(), ..Config::default() };
        let before = config.session().unwrap().model;
        config.languages = vec!["hi-IN".into()];
        assert_ne!(config.session().unwrap().model, before, "nothing was chosen");
        config.providers.entry(catalog::LOCAL.into()).or_default().model = before.clone();
        assert_eq!(config.session().unwrap().model, before);
    }

    #[test]
    fn inv02_languages_are_reduced_to_their_base() {
        assert!(Config::default().languages.is_empty(), "no language is chosen for the user");
        let config = Config { languages: ["en-US", "en-GB", "cmn-Hans-CN"].map(Into::into).into(), ..Config::default() };
        assert_eq!(config.session().unwrap().base_languages(), ["en", "zh"]);
        assert_eq!(config.session().unwrap().only_language(), None);
    }
}
