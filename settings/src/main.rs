//! Settings of Sorime.

mod backend;
mod listener;
mod shortcut;
mod voice;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QQuickStyle, QString, QUrl};
use cxx_qt_lib_extras::QApplication;

fn main() {
    sorime::i18n::init();
    // KDE styles and the dialogs of KeySequenceItem need a QApplication.
    let mut app = QApplication::new();
    QGuiApplication::set_desktop_file_name(&QString::from("sorime-settings"));
    if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none() {
        QQuickStyle::set_style(&QString::from("org.kde.desktop"));
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/sorime/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
