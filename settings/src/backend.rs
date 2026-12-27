//! State behind the settings window. Every change is saved at once.

use crate::shortcut;
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use sorime::{
    catalog::{self, Kind, PROVIDERS},
    config::{self, Config, MAX_VOCABULARY, ProviderConfig, Replacement},
    connection,
    i18n::{self, trf},
    input_method, languages, models, secret,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    env,
    fmt::Display,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;

        include!("sorime-settings/keys.h");
        #[cxx_name = "keyCodes"]
        fn key_codes(text: &QString) -> QList_i32;
        #[cxx_name = "keyText"]
        fn key_text(code: i32) -> QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, providers)]
        #[qproperty(QString, provider)]
        #[qproperty(QString, model)]
        #[qproperty(QString, base_url)]
        #[qproperty(QString, settings)]
        #[qproperty(bool, one_language)]
        #[qproperty(bool, known_model)]
        #[qproperty(bool, live_model)]
        #[qproperty(bool, unlisted_languages)]
        #[qproperty(QStringList, offered_languages)]
        #[qproperty(QStringList, missing_languages)]
        #[qproperty(i32, word_limit)]
        #[qproperty(bool, has_key)]
        #[qproperty(f64, model_bytes)]
        #[qproperty(bool, model_ready)]
        #[qproperty(bool, downloading)]
        #[qproperty(f64, downloaded)]
        #[qproperty(QStringList, languages)]
        #[qproperty(QString, api_key_command)]
        #[qproperty(QString, source)]
        #[qproperty(bool, interim)]
        #[qproperty(bool, notifications)]
        #[qproperty(bool, keep_awake)]
        #[qproperty(QStringList, vocabulary)]
        #[qproperty(QStringList, replacement_from)]
        #[qproperty(QStringList, replacement_to)]
        #[qproperty(QStringList, source_names)]
        #[qproperty(QStringList, source_labels)]
        #[qproperty(QString, shortcut)]
        #[qproperty(bool, input_method_ready)]
        #[qproperty(QString, input_method)]
        #[qproperty(QStringList, input_method_ids)]
        #[qproperty(QStringList, input_method_names)]
        #[qproperty(QString, detected_input_method)]
        #[qproperty(QString, error)]
        #[qproperty(bool, testing)]
        #[qproperty(bool, test_passed)]
        #[qproperty(QString, test_result)]
        type Backend = super::BackendRust;

        /// Translates a text of the window.
        #[qinvokable]
        fn tr(self: &Self, text: &QString) -> QString;

        /// Reads everything again that may have changed outside of this window.
        #[qinvokable]
        fn reload(self: Pin<&mut Self>);

        #[qinvokable]
        fn save(self: Pin<&mut Self>);

        #[qinvokable]
        fn change_provider(self: Pin<&mut Self>, id: &QString);

        #[qinvokable]
        fn change_model(self: Pin<&mut Self>, model: &QString);

        /// Changes a setting of the model. The value is JSON, `null` for the default.
        #[qinvokable]
        fn change_setting(self: Pin<&mut Self>, key: &QString, value: &QString);

        /// Puts the API key of the provider into the keyring. An empty one removes it.
        #[qinvokable]
        fn store_key(self: Pin<&mut Self>, key: &QString);

        #[qinvokable]
        fn download_model(self: Pin<&mut Self>);

        #[qinvokable]
        fn stop_download(self: Pin<&mut Self>);

        #[qinvokable]
        fn remove_model(self: Pin<&mut Self>);

        /// Words separated by commas. Returns whether all of them are in the list now.
        #[qinvokable]
        fn add_words(self: Pin<&mut Self>, text: &QString) -> bool;

        #[qinvokable]
        fn remove_word(self: Pin<&mut Self>, index: i32);

        #[qinvokable]
        fn add_replacement(self: Pin<&mut Self>, from: &QString, to: &QString) -> bool;

        #[qinvokable]
        fn remove_replacement(self: Pin<&mut Self>, index: i32);

        #[qinvokable]
        fn set_language(self: Pin<&mut Self>, code: &QString, enabled: bool);

        #[qinvokable]
        fn change_shortcut(self: Pin<&mut Self>, keys: &QString);

        #[qinvokable]
        fn test_connection(self: Pin<&mut Self>);

        #[qinvokable]
        fn toggle_dictation(self: Pin<&mut Self>);

        /// Desktop file name, empty for the detected one.
        #[qinvokable]
        fn change_input_method(self: Pin<&mut Self>, id: &QString);

        #[qinvokable]
        fn activate_proxy(self: Pin<&mut Self>);
    }

    impl cxx_qt::Threading for Backend {}
}

#[derive(Default)]
pub struct BackendRust {
    /// JSON list of the catalog.
    providers: QString,
    provider: QString,
    /// These belong to the chosen provider.
    model: QString,
    base_url: QString,
    api_key_command: QString,
    /// JSON list of what the chosen model can do. Not updated by `change_setting`: the window
    /// already shows the new value.
    settings: QString,
    one_language: bool,
    /// The model is in the catalog, so its settings and languages are known.
    known_model: bool,
    /// Text appears while the user speaks.
    live_model: bool,
    /// Nobody says which languages the model recognizes.
    unlisted_languages: bool,
    /// Languages to choose from. The user can enter others.
    offered_languages: QStringList,
    /// Chosen languages that the model does not recognize, or not together with the others.
    missing_languages: QStringList,
    word_limit: i32,
    has_key: bool,
    /// 0 unless the model can be downloaded.
    model_bytes: f64,
    model_ready: bool,
    downloading: bool,
    /// Part of the file, 0 to 1.
    downloaded: f64,
    stop_download: Arc<AtomicBool>,
    /// Settings of all providers. `model`, `base_url` and `api_key_command` are copied back by `config`.
    all: BTreeMap<String, ProviderConfig>,
    languages: QStringList,
    source: QString,
    interim: bool,
    notifications: bool,
    keep_awake: bool,
    vocabulary: QStringList,
    replacement_from: QStringList,
    replacement_to: QStringList,
    source_names: QStringList,
    source_labels: QStringList,
    shortcut: QString,
    input_method_ready: bool,
    input_method: QString,
    input_method_ids: QStringList,
    input_method_names: QStringList,
    /// Name of the input method that an empty `input_method` stands for.
    detected_input_method: QString,
    error: QString,
    testing: bool,
    test_passed: bool,
    test_result: QString,
    chosen_mode: Option<config::Mode>,
    wake: config::Wake,
    /// The file was read. An unreadable file is never overwritten.
    loaded: bool,
}

fn list(items: impl IntoIterator<Item = impl AsRef<str>>) -> QStringList {
    items.into_iter().map(|s| QString::from(s.as_ref())).collect()
}

fn strings(list: &QStringList) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

fn providers() -> String {
    let providers = PROVIDERS.iter().map(|p| {
        json!({
            "id": p.id, "name": i18n::tr(p.name), "baseUrl": p.base_url, "keyPage": p.key_page,
            "models": p.models, "local": p.is_local(),
        })
    });
    json!(providers.collect::<Vec<_>>()).to_string()
}

fn settings(provider: &catalog::Provider, model: &str, values: &toml::Table) -> String {
    let settings = provider.settings(model).map(|s| {
        let mut entry = json!({
            "key": s.key, "label": i18n::tr(s.label), "hint": i18n::tr(s.hint), "value": values.get(s.key),
        });
        let details = match s.kind {
            Kind::Switch { default } => json!({ "kind": "switch", "default": default }),
            Kind::Choice(choices) => json!({
                "kind": "choice",
                "values": choices.iter().map(|c| c.0).collect::<Vec<_>>(),
                "labels": choices.iter().map(|c| i18n::tr(c.1)).collect::<Vec<_>>(),
            }),
            Kind::Number { min, max, step, decimals } => {
                json!({ "kind": "number", "min": min, "max": max, "step": step, "decimals": decimals })
            }
            Kind::Text => json!({ "kind": "text" }),
        };
        if let (Some(entry), serde_json::Value::Object(details)) = (entry.as_object_mut(), details) {
            entry.extend(details);
        }
        entry
    });
    json!(settings.collect::<Vec<_>>()).to_string()
}

impl BackendRust {
    fn config(&self) -> Config {
        let mut providers = self.all.clone();
        let own = providers.entry(self.provider.to_string()).or_default();
        if self.provider.to_string() != catalog::LOCAL {
            own.model = self.model.to_string().trim().into();
        } // Otherwise only a choice is stored, because the default follows the languages.
        own.base_url = self.base_url.to_string().trim().into();
        own.api_key_command = self.api_key_command.to_string().trim().into();
        providers.retain(|_, p| *p != ProviderConfig::default());
        Config {
            mode: self.chosen_mode,
            wake: self.wake.clone(),
            provider: self.provider.to_string(),
            languages: strings(&self.languages),
            source: Some(self.source.to_string()).filter(|s| !s.is_empty()),
            interim: self.interim,
            notifications: self.notifications,
            keep_awake: self.keep_awake,
            input_method: Some(self.input_method.to_string()).filter(|s| !s.is_empty()),
            vocabulary: strings(&self.vocabulary),
            replacements: strings(&self.replacement_from)
                .into_iter()
                .zip(strings(&self.replacement_to))
                .map(|(from, to)| Replacement { from, to })
                .collect(),
            providers,
        }
    }
}

#[derive(Deserialize)]
struct Source {
    name: String,
    description: String,
    /// Null unless the source records the output of a sink.
    monitor_source: Option<String>,
}

/// Names and labels of the microphones.
fn sources() -> Vec<(String, String)> {
    let output = Command::new("pactl").args(["-f", "json", "list", "sources"]).env("LC_ALL", "C.UTF-8").output();
    let sources: Vec<Source> = output.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    let is_monitor = |s: &Source| s.name.ends_with(".monitor") || s.monitor_source.as_ref().is_some_and(|m| !m.is_empty());
    sources.into_iter().filter(|s| !is_monitor(s)).map(|s| (s.name, s.description)).collect()
}

fn block_on<T, E: Display>(work: impl Future<Output = Result<T, E>>) -> Result<T, String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(work).map_err(|e| e.to_string())
}

fn test(config: &Config) -> Result<(), String> {
    let session = config.session()?;
    let key = config.api_key()?;
    block_on(connection::check(&session, &key))
}

impl qobject::Backend {
    fn tr(&self, text: &QString) -> QString {
        QString::from(&i18n::tr(&text.to_string()))
    }

    fn reload(mut self: Pin<&mut Self>) {
        match Config::load(&config::path()) {
            Ok(c) => {
                self.as_mut().rust_mut().loaded = true;
                self.as_mut().set_error(QString::default());
                self.as_mut().set_languages(list(&c.languages));
                self.as_mut().set_source(QString::from(c.source.as_deref().unwrap_or_default()));
                self.as_mut().set_interim(c.interim);
                self.as_mut().set_notifications(c.notifications);
                self.as_mut().set_keep_awake(c.keep_awake);
                self.as_mut().set_input_method(QString::from(c.input_method.as_deref().unwrap_or_default()));
                self.as_mut().set_vocabulary(list(&c.vocabulary));
                self.as_mut().set_replacement_from(list(c.replacements.iter().map(|r| &r.from)));
                self.as_mut().set_replacement_to(list(c.replacements.iter().map(|r| &r.to)));
                self.as_mut().set_providers(QString::from(&providers()));
                self.as_mut().set_offered_languages(list(languages::OFFERED));
                self.as_mut().rust_mut().chosen_mode = c.mode;
                self.as_mut().rust_mut().wake = c.wake;
                self.as_mut().rust_mut().all = c.providers;
                self.as_mut().show_provider(&c.provider);
            }
            Err(e) => {
                self.as_mut().rust_mut().loaded = false;
                self.as_mut().set_error(QString::from(&trf("The settings file cannot be read, so nothing is saved. {}", e)));
            }
        }
        // These ask other processes.
        let qt = self.qt_thread();
        thread::spawn(move || {
            let (names, labels): (Vec<_>, Vec<_>) = sources().into_iter().unzip();
            let ready = input_method::current().is_some_and(|id| id == input_method::PROXY);
            let methods = input_method::installed();
            let detected = input_method::detect(&methods).map(|m| m.name.clone()).unwrap_or_default();
            let key = block_on(shortcut::get()).unwrap_or(0);
            let _ = qt.queue(move |mut this| {
                this.as_mut().set_source_labels(list(labels));
                this.as_mut().set_source_names(list(names));
                this.as_mut().set_input_method_ready(ready);
                this.as_mut().set_input_method_names(list(methods.iter().map(|m| &m.name)));
                this.as_mut().set_input_method_ids(list(methods.iter().map(|m| &m.id)));
                this.as_mut().set_detected_input_method(QString::from(&detected));
                this.as_mut().set_shortcut(qobject::key_text(key));
            });
        });
    }

    fn save(mut self: Pin<&mut Self>) {
        if !self.loaded {
            return;
        }
        // `Voice` changes these two in the same file.
        if let Ok(c) = Config::load(&config::path()) {
            let mut rust = self.as_mut().rust_mut();
            (rust.chosen_mode, rust.wake) = (c.mode, c.wake);
        }
        let error = self.config().save(&config::path()).err();
        let message = error.map_or_else(QString::default, |e| QString::from(&trf("Could not save: {}", e)));
        self.as_mut().set_error(message);
        self.set_test_result(QString::default());
    }

    /// Shows the stored settings of a provider.
    fn show_provider(mut self: Pin<&mut Self>, id: &str) {
        let own = self.all.get(id).cloned().unwrap_or_default();
        let Some(provider) = catalog::provider(id) else {
            // From a newer version, or a typo. Another service must not take its place, because it
            // would get the voice of the user.
            self.as_mut().set_provider(QString::from(id));
            self.as_mut().set_base_url(QString::from(&own.base_url));
            self.as_mut().set_api_key_command(QString::from(&own.api_key_command));
            self.as_mut().set_model(QString::from(&own.model));
            self.as_mut().set_settings(QString::from("[]"));
            self.as_mut().set_model_bytes(0.0);
            self.set_error(QString::from(&trf("Unknown provider: {}", id)));
            return;
        };
        let model = if own.model.is_empty() { provider.default_model(&strings(&self.languages)) } else { &own.model };
        let changed = self.provider.to_string() != provider.id;
        self.as_mut().set_provider(QString::from(provider.id));
        self.as_mut().set_base_url(QString::from(&own.base_url));
        self.as_mut().set_api_key_command(QString::from(&own.api_key_command));
        self.as_mut().set_model(QString::from(model));
        self.as_mut().set_one_language(provider.prefers_one_language(model));
        self.as_mut().set_word_limit(provider.word_limit(model) as i32);
        self.as_mut().set_settings(QString::from(&settings(provider, model, &own.settings)));
        self.as_mut().set_known_model(provider.knows(model));
        self.as_mut().set_live_model(provider.is_live(model));
        self.as_mut().set_unlisted_languages(languages::is_unlisted(model));
        self.as_mut().check_languages();
        let file = models::model(model).filter(|_| provider.is_local());
        self.as_mut().set_model_bytes(file.map_or(0.0, |f| f.bytes as f64));
        self.as_mut().set_model_ready(file.is_none_or(|f| f.is_downloaded()));
        // Not each time the window is activated: closing a password dialog of the keyring does that.
        if changed && !provider.is_local() {
            self.look_up_key(provider.id);
        }
    }

    fn check_languages(self: Pin<&mut Self>) {
        let (model, chosen) = (self.model.to_string(), strings(&self.languages));
        let count = languages::count(&chosen);
        let missing = list(chosen.iter().filter(|l| !languages::supports(&model, l, count)));
        self.set_missing_languages(missing);
    }

    /// The keyring may ask for its password, so the window does not wait for it.
    fn look_up_key(mut self: Pin<&mut Self>, provider: &'static str) {
        self.as_mut().set_has_key(false);
        let qt = self.qt_thread();
        thread::spawn(move || {
            let found = secret::load(provider).is_ok_and(|k| k.is_some());
            let _ = qt.queue(move |mut this| {
                if this.provider.to_string() == provider {
                    this.as_mut().set_has_key(found);
                }
            });
        });
    }

    fn change_provider(mut self: Pin<&mut Self>, id: &QString) {
        self.as_mut().keep_provider();
        self.as_mut().show_provider(&id.to_string());
        self.save();
    }

    fn change_model(mut self: Pin<&mut Self>, model: &QString) {
        self.as_mut().set_model(model.clone());
        self.as_mut().choose_model();
        self.as_mut().show_again();
        self.save();
    }

    /// From now on the shown model stays, whatever the default is.
    fn choose_model(mut self: Pin<&mut Self>) {
        let (provider, model) = (self.provider.to_string(), self.model.to_string());
        self.as_mut().rust_mut().all.entry(provider).or_default().model = model.trim().into();
    }

    fn show_again(mut self: Pin<&mut Self>) {
        self.as_mut().keep_provider();
        let provider = self.provider.to_string();
        self.show_provider(&provider);
    }

    /// Copies the shown settings to those of all providers.
    fn keep_provider(self: Pin<&mut Self>) {
        let all = self.config().providers;
        self.rust_mut().all = all;
    }

    fn change_setting(mut self: Pin<&mut Self>, key: &QString, value: &QString) {
        let value: Option<toml::Value> = serde_json::from_str(&value.to_string()).ok().flatten();
        let provider = self.provider.to_string();
        let mut rust = self.as_mut().rust_mut();
        let settings = &mut rust.all.entry(provider).or_default().settings;
        match value {
            Some(value) => drop(settings.insert(key.to_string(), value)),
            None => drop(settings.remove(&key.to_string())),
        }
        self.save();
    }

    fn store_key(self: Pin<&mut Self>, key: &QString) {
        let (provider, key) = (self.provider.to_string(), key.to_string().trim().to_owned());
        let qt = self.qt_thread();
        thread::spawn(move || {
            let result = secret::store(&provider, &key);
            let _ = qt.queue(move |mut this| {
                this.as_mut().set_test_result(QString::default());
                match result {
                    Ok(()) if this.provider.to_string() == provider => this.as_mut().set_has_key(!key.is_empty()),
                    Ok(()) => {}
                    Err(e) => this.as_mut().set_error(QString::from(&e)),
                }
            });
        });
    }

    fn download_model(mut self: Pin<&mut Self>) {
        let Some(model) = models::model(&self.model.to_string()).filter(|_| !self.downloading) else { return };
        // Another language must not replace a model that was downloaded.
        self.as_mut().choose_model();
        self.as_mut().save();
        let stop = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().stop_download = stop.clone();
        self.as_mut().set_error(QString::default());
        self.as_mut().set_downloaded(0.0);
        self.as_mut().set_downloading(true);
        let qt = self.qt_thread();
        thread::spawn(move || {
            let mut shown = 0;
            let result = model.download(|bytes| {
                let part = bytes * 1000 / model.bytes;
                if part != shown {
                    shown = part;
                    let _ = qt.queue(move |mut this| this.as_mut().set_downloaded(part as f64 / 1000.0));
                }
                !stop.load(Ordering::Relaxed)
            });
            let _ = qt.queue(move |mut this| {
                this.as_mut().set_downloading(false);
                if let Err(e) = result
                    && !stop.load(Ordering::Relaxed)
                {
                    this.as_mut().set_error(QString::from(&e));
                }
                if this.model.to_string() == model.id {
                    this.as_mut().set_model_ready(model.is_downloaded());
                }
            });
        });
    }

    fn stop_download(self: Pin<&mut Self>) {
        self.stop_download.store(true, Ordering::Relaxed);
    }

    fn remove_model(mut self: Pin<&mut Self>) {
        let Some(model) = models::model(&self.model.to_string()) else { return };
        if let Err(e) = model.remove() {
            self.as_mut().set_error(QString::from(&trf("Could not remove the model: {}", e)));
        }
        self.set_model_ready(model.is_downloaded());
    }

    fn add_words(mut self: Pin<&mut Self>, text: &QString) -> bool {
        let mut words = strings(&self.vocabulary);
        for word in text.to_string().split([',', '\n']).map(str::trim).filter(|w| !w.is_empty()) {
            if words.iter().any(|w| w == word) {
                continue;
            }
            if words.len() == MAX_VOCABULARY {
                return false;
            }
            words.push(word.to_owned());
        }
        self.as_mut().set_vocabulary(list(words));
        self.save();
        true
    }

    fn remove_word(mut self: Pin<&mut Self>, index: i32) {
        let mut words = strings(&self.vocabulary);
        words.remove(index as usize);
        self.as_mut().set_vocabulary(list(words));
        self.save();
    }

    fn add_replacement(self: Pin<&mut Self>, from: &QString, to: &QString) -> bool {
        let (from, to) = (from.to_string().trim().to_owned(), to.to_string().trim().to_owned());
        if from.is_empty() {
            return false;
        }
        let (mut all_from, mut all_to) = (strings(&self.replacement_from), strings(&self.replacement_to));
        if let Some(i) = all_from.iter().position(|f| *f == from) {
            all_to[i] = to;
        } else {
            all_from.push(from);
            all_to.push(to);
        }
        self.set_replacements(&all_from, &all_to);
        true
    }

    fn remove_replacement(self: Pin<&mut Self>, index: i32) {
        let (mut from, mut to) = (strings(&self.replacement_from), strings(&self.replacement_to));
        from.remove(index as usize);
        to.remove(index as usize);
        self.set_replacements(&from, &to);
    }

    fn set_replacements(mut self: Pin<&mut Self>, from: &[String], to: &[String]) {
        self.as_mut().set_replacement_to(list(to));
        self.as_mut().set_replacement_from(list(from));
        self.save();
    }

    fn set_language(mut self: Pin<&mut Self>, code: &QString, enabled: bool) {
        let code = code.to_string().trim().to_owned();
        let mut languages = strings(&self.languages);
        languages.retain(|l| *l != code);
        if enabled && !code.is_empty() {
            languages.push(code);
        }
        self.as_mut().set_languages(list(languages));
        // The default model may be another one now.
        self.as_mut().show_again();
        self.save();
    }

    fn change_shortcut(mut self: Pin<&mut Self>, keys: &QString) {
        let code = qobject::key_codes(keys).get(0).copied().unwrap_or(0);
        match block_on(shortcut::set(code)) {
            Ok(now) => {
                let refused = now != code;
                self.as_mut().set_error(if refused {
                    QString::from(&i18n::tr("KWin did not accept the shortcut. Try another key."))
                } else {
                    QString::default()
                });
                self.set_shortcut(qobject::key_text(now));
            }
            Err(e) => self.set_error(QString::from(&trf("Could not change the shortcut: {}", e))),
        }
    }

    fn test_connection(mut self: Pin<&mut Self>) {
        if self.testing {
            return;
        }
        self.as_mut().set_testing(true);
        self.as_mut().set_test_result(QString::default());
        let config = self.config();
        let qt = self.qt_thread();
        thread::spawn(move || {
            let result = test(&config);
            let _ = qt.queue(move |mut this| {
                this.as_mut().set_testing(false);
                if this.config() != config {
                    // The result is not about the settings that are shown now.
                    return;
                }
                this.as_mut().set_test_passed(result.is_ok());
                let text = result.err().map_or_else(|| i18n::tr("Connected, and the settings were accepted. Speak below to try the recognition."), |e| trf("Could not connect. {}", e));
                this.as_mut().set_test_result(QString::from(&text));
            });
        });
    }

    fn toggle_dictation(self: Pin<&mut Self>) {
        let sibling = env::current_exe().ok().map(|p| p.with_file_name("sorime")).filter(|p| p.exists());
        self.launch(Command::new(sibling.unwrap_or_else(|| "sorime".into())));
    }

    fn change_input_method(mut self: Pin<&mut Self>, id: &QString) {
        let before = self.input_method.clone();
        self.as_mut().set_input_method(id.clone());
        self.as_mut().save();
        if !self.loaded || !self.error.is_empty() {
            return;
        }
        if let Err(e) = input_method::restart_proxy() {
            // The window has to show what is running.
            self.as_mut().set_input_method(before);
            self.as_mut().save();
            let busy = e.kind() == std::io::ErrorKind::ResourceBusy;
            self.set_error(QString::from(&if busy {
                i18n::tr("The input method cannot change during a dictation. Stop it and choose again.")
            } else {
                trf("Could not restart the input method: {}", e)
            }));
        }
    }

    fn activate_proxy(mut self: Pin<&mut Self>) {
        match input_method::activate_proxy() {
            Ok(()) => self.reload(),
            Err(e) => self.as_mut().set_error(QString::from(&trf("Could not connect dictation: {}", e))),
        }
    }

    fn launch(self: Pin<&mut Self>, mut command: Command) {
        match command.spawn() {
            Ok(mut child) => drop(thread::spawn(move || child.wait())),
            Err(e) => self.set_error(QString::from(&trf("Could not start it: {}", e))),
        }
    }
}
