//! State behind the settings window. Every change is saved at once.

use crate::shortcut;
use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use sorime::{
    config::{self, Config, MAX_VOCABULARY, Replacement, Sensitivity},
    gemini,
    i18n::{self, trf},
    input_method,
};
use serde::Deserialize;
use std::{env, fmt::Display, process::Command, thread};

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
        #[qproperty(QString, url)]
        #[qproperty(QString, model)]
        #[qproperty(QStringList, languages)]
        #[qproperty(QString, api_key_command)]
        #[qproperty(QString, source)]
        #[qproperty(i32, silence_ms)]
        #[qproperty(i32, prefix_padding_ms)]
        #[qproperty(i32, start_sensitivity)]
        #[qproperty(i32, end_sensitivity)]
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
    url: QString,
    model: QString,
    languages: QStringList,
    api_key_command: QString,
    source: QString,
    /// 0: decided by the server.
    silence_ms: i32,
    prefix_padding_ms: i32,
    /// Index of `SENSITIVITIES`.
    start_sensitivity: i32,
    end_sensitivity: i32,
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
    /// The file was read. An unreadable file is never overwritten.
    loaded: bool,
}

const SENSITIVITIES: [Sensitivity; 3] = [Sensitivity::Default, Sensitivity::Low, Sensitivity::High];

fn list(items: impl IntoIterator<Item = impl AsRef<str>>) -> QStringList {
    items.into_iter().map(|s| QString::from(s.as_ref())).collect()
}

fn strings(list: &QStringList) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

fn index(value: Sensitivity) -> i32 {
    SENSITIVITIES.iter().position(|s| *s == value).unwrap_or(0) as i32
}

impl BackendRust {
    fn config(&self) -> Config {
        let optional = |ms: i32| u32::try_from(ms).ok().filter(|ms| *ms > 0);
        let sensitivity = |i: i32| SENSITIVITIES.get(i as usize).copied().unwrap_or_default();
        Config {
            url: self.url.to_string().trim().into(),
            model: self.model.to_string().trim().into(),
            languages: strings(&self.languages),
            api_key_command: self.api_key_command.to_string(),
            source: Some(self.source.to_string()).filter(|s| !s.is_empty()),
            silence_ms: optional(self.silence_ms),
            prefix_padding_ms: optional(self.prefix_padding_ms),
            start_sensitivity: sensitivity(self.start_sensitivity),
            end_sensitivity: sensitivity(self.end_sensitivity),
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
    let key = config.api_key()?;
    block_on(async {
        let mut ws = gemini::connect(config, &key).await.map_err(|e| e.message().to_owned())?;
        let _ = ws.close(None).await;
        Ok::<_, String>(())
    })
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
                self.as_mut().set_url(QString::from(&c.url));
                self.as_mut().set_model(QString::from(&c.model));
                self.as_mut().set_languages(list(&c.languages));
                self.as_mut().set_api_key_command(QString::from(&c.api_key_command));
                self.as_mut().set_source(QString::from(c.source.as_deref().unwrap_or_default()));
                self.as_mut().set_silence_ms(c.silence_ms.unwrap_or(0) as i32);
                self.as_mut().set_prefix_padding_ms(c.prefix_padding_ms.unwrap_or(0) as i32);
                self.as_mut().set_start_sensitivity(index(c.start_sensitivity));
                self.as_mut().set_end_sensitivity(index(c.end_sensitivity));
                self.as_mut().set_interim(c.interim);
                self.as_mut().set_notifications(c.notifications);
                self.as_mut().set_keep_awake(c.keep_awake);
                self.as_mut().set_input_method(QString::from(c.input_method.as_deref().unwrap_or_default()));
                self.as_mut().set_vocabulary(list(&c.vocabulary));
                self.as_mut().set_replacement_from(list(c.replacements.iter().map(|r| &r.from)));
                self.as_mut().set_replacement_to(list(c.replacements.iter().map(|r| &r.to)));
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
        let error = self.config().save(&config::path()).err();
        let message = error.map_or_else(QString::default, |e| QString::from(&trf("Could not save: {}", e)));
        self.as_mut().set_error(message);
        self.set_test_result(QString::default());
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
        let code = code.to_string();
        let mut languages = strings(&self.languages);
        languages.retain(|l| *l != code);
        if enabled {
            languages.push(code);
        }
        self.as_mut().set_languages(list(languages));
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
                this.as_mut().set_test_passed(result.is_ok());
                let text = result.err().map_or_else(|| i18n::tr("Connected. These settings work."), |e| trf("Could not connect. {}", e));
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
