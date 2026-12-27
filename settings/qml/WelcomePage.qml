import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import sorime

// The first question, because everything else follows from it. Also shown to compare the two again.
Kirigami.ScrollablePage {
    id: page

    signal done

    title: Backend.tr("How do you want to start?")
    header: ErrorBanner {}

    ColumnLayout {
        spacing: Kirigami.Units.gridUnit

        ColumnLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: Kirigami.Units.gridUnit * 34
            Layout.topMargin: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.smallSpacing

            Kirigami.Heading {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                text: Backend.tr("Speak, and it is written")
                level: 1
                wrapMode: Text.Wrap
            }
            Controls.Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                text: Backend.tr("Choose how a dictation starts. You can change this at any time.")
                color: Kirigami.Theme.disabledTextColor
                wrapMode: Text.Wrap
            }
        }

        GridLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 44
            columns: page.width > Kirigami.Units.gridUnit * 34 ? 2 : 1
            columnSpacing: Kirigami.Units.gridUnit
            rowSpacing: Kirigami.Units.gridUnit
            uniformCellWidths: true

            ModeCard {
                id: button

                Layout.fillWidth: true
                Layout.fillHeight: true
                text: Backend.tr("With a key")
                icon.name: "input-keyboard-symbolic"
                checked: Voice.mode !== "wake"
                summary: Backend.tr("Press a shortcut, speak, and press it again.")
                microphone: Backend.tr("The microphone is on only while you dictate")
                facts: [
                    { icon: "checkmark-symbolic", text: Backend.tr("Ready at once, with nothing to train") },
                    { icon: "checkmark-symbolic", text: Backend.tr("Nothing starts by accident") },
                    { icon: "dialog-warning-symbolic", text: Backend.tr("You need a hand on the keyboard") }
                ]
            }
            ModeCard {
                id: wake

                Layout.fillWidth: true
                Layout.fillHeight: true
                text: Backend.tr("With your own word")
                icon.name: "audio-input-microphone-symbolic"
                checked: Voice.mode === "wake"
                alwaysOn: true
                summary: Backend.tr("Say a word that you choose, and go on speaking. A pause ends it. The shortcut works too.")
                microphone: Backend.tr("The microphone is always on")
                facts: [
                    { icon: "lock-symbolic", text: Backend.tr("Only this computer listens for the word. Until it is heard, nothing is stored or sent") },
                    { icon: "checkmark-symbolic", text: Backend.tr("Your hands stay free, and you can pause it at any time") },
                    { icon: "dialog-warning-symbolic", text: Backend.tr("You read about 60 lines, and your graphics card trains the word for up to half an hour") },
                    { icon: "dialog-warning-symbolic", text: Backend.tr("A similar word can start it by mistake") }
                ]
            }
        }

        Controls.Button {
            Layout.alignment: Qt.AlignHCenter
            Layout.bottomMargin: Kirigami.Units.gridUnit
            highlighted: true
            text: wake.checked ? Backend.tr("Listen for my word") : Backend.tr("Use a key")
            icon.name: "go-next-symbolic"
            onClicked: {
                Voice.chooseMode(wake.checked ? "wake" : "button");
                page.done();
            }
        }
    }
}
