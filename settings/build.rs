use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("sorime").qml_files([
        "qml/Main.qml",
        "qml/ErrorBanner.qml",
            "qml/InputRow.qml",
            "qml/ListEntry.qml",
        "qml/GeneralPage.qml",
        "qml/RecognitionPage.qml",
            "qml/SettingDelegate.qml",
        "qml/DictionaryPage.qml",
    ]))
    .crate_include_root(Some("src".into()))
    .files(["src/backend.rs"])
    .build();
}
