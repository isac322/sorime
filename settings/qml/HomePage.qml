import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import org.kde.kquickcontrols as KQuickControls
import sorime

// What happens now, and how to dictate. Only what the chosen mode needs is here.
FormCard.FormCardPage {
    id: page

    readonly property bool wake: Voice.mode === "wake"
    readonly property var words: JSON.parse(Voice.words)
    readonly property var word: words.find(w => w.id === Voice.chosen) ?? null
    readonly property var provider: JSON.parse(Backend.providers()).find(p => p.id === Backend.provider) ?? null
    readonly property bool recognizerReady: provider !== null && (provider.local ? Backend.modelReady : Backend.hasKey || Backend.apiKeyCommand !== "" || Backend.baseUrl !== "")
    readonly property bool listening: wake && Voice.state === "listening"
    // Only a dictation after the wake word ends by itself.
    readonly property bool byKey: Voice.state === "dictating_by_key"
    readonly property bool dictating: byKey || Voice.state === "dictating"
    readonly property bool finishing: Voice.state === "finishing"

    title: Backend.tr("Dictation")
    header: ErrorBanner {}

    function openWord(id) {
        applicationWindow().pageStack.push(Qt.resolvedUrl("WordPage.qml"), { wordId: id });
    }

    Component.onCompleted: Voice.watch(true, false)
    Component.onDestruction: Voice.watch(false, false)

    RowLayout {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: Kirigami.Units.gridUnit
        spacing: 0

        Controls.ButtonGroup { id: modes }
        Controls.Button {
            text: Backend.tr("Key")
            icon.name: "input-keyboard-symbolic"
            checkable: true
            checked: !page.wake
            Controls.ButtonGroup.group: modes
            onClicked: Voice.chooseMode("button")
        }
        Controls.Button {
            text: Backend.tr("Wake word")
            icon.name: "audio-input-microphone-symbolic"
            checkable: true
            checked: page.wake
            Controls.ButtonGroup.group: modes
            onClicked: Voice.chooseMode("wake")
        }
        Controls.ToolButton {
            icon.name: "help-about-symbolic"
            text: Backend.tr("Compare the two")
            display: Controls.AbstractButton.IconOnly
            Controls.ToolTip.text: text
            Controls.ToolTip.visible: hovered
            onClicked: applicationWindow().compare()
        }
    }

    ColumnLayout {
        Layout.margins: Kirigami.Units.gridUnit
        spacing: Kirigami.Units.largeSpacing

        Orb {
            Layout.alignment: Qt.AlignHCenter
            live: page.listening || page.dictating
            // A page below another one stays "visible".
            level: page.isCurrentPage ? Voice.level : 0
            tint: page.dictating ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.highlightColor
            icon: page.wake && !page.byKey ? "audio-input-microphone-symbolic" : "input-keyboard-symbolic"
        }
        Kirigami.Heading {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: {
                if (page.dictating) {
                    return Backend.tr("Writing what you say");
                }
                if (page.finishing) {
                    return Backend.tr("Writing the last words");
                }
                if (!page.wake) {
                    return Backend.shortcut === "" ? Backend.tr("Choose a shortcut") : Backend.tr("Press %1 and speak").arg(Backend.shortcut);
                }
                if (page.word === null) {
                    return Backend.tr("Choose your word");
                }
                switch (Voice.state) {
                case "listening": return Backend.tr("Say “%1” and go on speaking").arg(page.word.text);
                case "paused": return Backend.tr("Paused");
                case "no_microphone": return Backend.tr("No microphone");
                default: return Backend.tr("Not listening");
                }
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 28
            Layout.alignment: Qt.AlignHCenter
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            color: Kirigami.Theme.disabledTextColor
            text: {
                if (page.wake && Voice.message !== "") {
                    return Voice.message;
                }
                if (page.finishing) {
                    return Backend.tr("The dictation has ended. Its last words are still being written.");
                }
                const local = page.provider === null || page.provider.local;
                if (page.byKey) {
                    const place = local ? Backend.tr("Your voice stays on this computer.") : Backend.tr("Your voice is sent to %1.").arg(page.provider.name);
                    const end = Backend.shortcut === "" ? Backend.tr("A pause does not end it.") : Backend.tr("A pause does not end it. Press %1 to stop.").arg(Backend.shortcut);
                    return place + " " + end;
                }
                if (page.dictating) {
                    return local ? Backend.tr("Your voice stays on this computer.") : Backend.tr("Your voice is sent to %1 until you pause.").arg(page.provider.name);
                }
                if (page.listening) {
                    return Backend.tr("The microphone is on, and only this computer listens. Nothing is stored or sent before the word.");
                }
                return Backend.tr("The microphone is off.");
            }
        }
        Controls.Button {
            Layout.alignment: Qt.AlignHCenter
            visible: page.wake && page.word !== null && ["listening", "paused"].includes(Voice.state)
            text: Voice.state === "paused" ? Backend.tr("Listen again") : Backend.tr("Pause")
            icon.name: Voice.state === "paused" ? "media-playback-start-symbolic" : "media-playback-pause-symbolic"
            onClicked: Voice.pause(Voice.state !== "paused")
        }
        Controls.Button {
            Layout.alignment: Qt.AlignHCenter
            visible: page.wake && page.words.length === 0
            highlighted: true
            text: Backend.tr("Create a wake word")
            icon.name: "list-add-symbolic"
            onClicked: page.openWord("")
        }
        Controls.Button {
            Layout.alignment: Qt.AlignHCenter
            visible: page.wake && page.word !== null && Voice.state === "off"
            text: Backend.tr("Start listening")
            icon.name: "media-playback-start-symbolic"
            onClicked: Voice.chooseMode("wake")
        }
    }

    // Disappears as soon as everything is ready.
    FormCard.FormHeader {
        title: Backend.tr("Still to do")
        visible: missing.visible
    }
    FormCard.FormCard {
        id: missing

        visible: !Backend.inputMethodReady || !page.recognizerReady

        FormCard.FormButtonDelegate {
            visible: !Backend.inputMethodReady
            icon.name: "network-connect-symbolic"
            text: Backend.tr("Connect dictation to KWin")
            description: Backend.tr("So that text can be entered. Your input method keeps working.")
            onClicked: Backend.activateProxy()
        }
        FormCard.FormButtonDelegate {
            visible: !page.recognizerReady
            icon.name: "audio-input-microphone-symbolic"
            text: Backend.tr("Set up speech recognition")
            description: Backend.tr("An online service, or a model on this computer.")
            onClicked: applicationWindow().open("RecognitionPage")
        }
    }

    FormCard.FormHeader {
        title: Backend.tr("Your wake words")
        visible: collection.visible
    }
    FormCard.FormCard {
        id: collection

        visible: page.wake && page.words.length > 0

        Repeater {
            model: page.words

            WordCard {
                required property var modelData

                word: modelData
                onOpened: page.openWord(modelData.id)
                onRemoved: {
                    removal.word = modelData;
                    removal.open();
                }
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormButtonDelegate {
            text: Backend.tr("Create a wake word")
            icon.name: "list-add-symbolic"
            onClicked: page.openWord("")
        }
    }

    FormCard.FormHeader {
        title: page.wake ? Backend.tr("Start and end") : Backend.tr("Shortcut")
    }
    FormCard.FormCard {
        FormCard.AbstractFormDelegate {
            background: null
            contentItem: RowLayout {
                ColumnLayout {
                    spacing: 0
                    Controls.Label {
                        Layout.fillWidth: true
                        text: Backend.tr("Start / stop dictation")
                        elide: Text.ElideRight
                    }
                    Controls.Label {
                        Layout.fillWidth: true
                        text: Backend.tr("Applications no longer receive this key.")
                        color: Kirigami.Theme.disabledTextColor
                        font: Kirigami.Theme.smallFont
                        wrapMode: Text.Wrap
                    }
                }
                KQuickControls.KeySequenceItem {
                    multiKeyShortcutsAllowed: false
                    onKeySequenceModified: Backend.changeShortcut("" + keySequence)

                    Binding on keySequence {
                        value: Backend.shortcut
                    }
                }
            }
        }
        FormCard.FormDelegateSeparator { visible: page.wake }
        FormCard.FormSpinBoxDelegate {
            visible: page.wake
            label: Backend.tr("Stop after this many seconds of silence")
            from: 1
            to: 15
            value: Math.round(Voice.silenceMs / 1000)
            onValueModified: Voice.changeSilence(value * 1000)
        }
    }

    FormCard.FormHeader { title: Backend.tr("Try it") }
    FormCard.FormCard {
        Layout.bottomMargin: Kirigami.Units.gridUnit

        FormCard.FormTextAreaDelegate {
            id: sample

            label: Backend.tr("Dictate here")
            placeholderText: page.wake && page.word !== null ? Backend.tr("Click here, say “%1”, and go on speaking.").arg(page.word.text) : Backend.tr("Press the button below and speak.")
        }
        FormCard.FormDelegateSeparator { visible: !page.wake }
        FormCard.FormButtonDelegate {
            visible: !page.wake
            text: Backend.tr("Start / stop dictation")
            icon.name: "audio-input-microphone-symbolic"
            onClicked: {
                sample.forceActiveFocus();
                Backend.toggleDictation();
            }
        }
    }

    Kirigami.PromptDialog {
        id: removal

        property var word: null

        title: Backend.tr("Remove “%1”?").arg(word?.text ?? "")
        subtitle: Backend.tr("The trained model and your recordings of it are deleted. This cannot be undone.")
        standardButtons: Kirigami.Dialog.Cancel
        customFooterActions: Kirigami.Action {
            text: Backend.tr("Remove")
            icon.name: "edit-delete-symbolic"
            onTriggered: {
                Voice.remove(removal.word.id);
                removal.close();
            }
        }
    }
}
