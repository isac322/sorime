use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("sorime").qml_files([
        "qml/Main.qml",
        "qml/WelcomePage.qml",
        "qml/HomePage.qml",
        "qml/WordPage.qml",
        "qml/ModeCard.qml",
        "qml/Orb.qml",
        "qml/WordCard.qml",
        "qml/ErrorBanner.qml",
            "qml/InputRow.qml",
            "qml/ListEntry.qml",
        "qml/GeneralPage.qml",
        "qml/RecognitionPage.qml",
            "qml/SettingDelegate.qml",
        "qml/DictionaryPage.qml",
    ]))
    .crate_include_root(Some("src".into()))
    .files(["src/backend.rs", "src/voice.rs"])
    .build();
}
