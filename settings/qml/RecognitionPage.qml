import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import sorime

FormCard.FormCardPage {
    id: page

    title: Backend.tr("Recognition")
    header: ErrorBanner {}

    readonly property var models: ["gemini-3.5-transcribe-live", "gemini-transcribe-live-1"]
    // Other languages can be added to the file. Those stay visible here.
    readonly property var languages: ["en-US", "en-GB", "ko-KR", "ja-JP", "cmn-Hans-CN", "yue-Hant-HK", "de-DE", "es-US", "fr-FR", "hi-IN", "it-IT", "pt-BR", "ru-RU", "vi-VN"]
    readonly property var allLanguages: languages.concat(Backend.languages.filter(code => !languages.includes(code)))

    function languageName(code) {
        // Qt knows Mandarin only as "zh".
        const locale = Qt.locale(code.replace("cmn-", "zh-"));
        return `${locale.nativeLanguageName} (${code})`;
    }

    FormCard.FormHeader {
        title: Backend.tr("Model")
    }
    FormCard.FormCard {
        FormCard.FormComboBoxDelegate {
            id: modelBox
            readonly property int saved: page.models.indexOf(Backend.model)
            property bool custom: saved < 0

            text: Backend.tr("Model")
            model: page.models.concat(Backend.tr("Other"))
            currentIndex: custom || saved < 0 ? page.models.length : saved
            onActivated: index => {
                custom = index === page.models.length;
                if (!custom) {
                    Backend.model = page.models[index];
                    Backend.save();
                }
                currentIndex = Qt.binding(() => custom || saved < 0 ? page.models.length : saved);
            }
        }
        FormCard.FormDelegateSeparator {
            visible: modelField.visible
        }
        FormCard.FormTextFieldDelegate {
            id: modelField
            label: Backend.tr("Model name")
            visible: modelBox.custom || modelBox.saved < 0
            text: Backend.model
            onEditingFinished: if (text.trim() !== "" && text !== Backend.model) {
                Backend.model = text.trim();
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormTextFieldDelegate {
            label: Backend.tr("Server address")
            text: Backend.url
            onEditingFinished: if (text !== Backend.url) {
                Backend.url = text.trim();
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormTextFieldDelegate {
            label: Backend.tr("Command that prints the API key")
            text: Backend.apiKeyCommand
            placeholderText: "secret-tool lookup service sorime"
            onEditingFinished: if (text !== Backend.apiKeyCommand) {
                Backend.apiKeyCommand = text;
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormButtonDelegate {
            text: Backend.testing ? Backend.tr("Connecting…") : Backend.tr("Test connection")
            description: Backend.tr("Checks that the server accepts these settings.")
            icon.name: "network-connect"
            enabled: !Backend.testing
            onClicked: {
                forceActiveFocus();
                Backend.testConnection();
            }
        }
    }
    Kirigami.InlineMessage {
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.largeSpacing
        type: Backend.testPassed ? Kirigami.MessageType.Positive : Kirigami.MessageType.Error
        text: Backend.testResult
        visible: text !== ""
    }

    FormCard.FormHeader {
        title: Backend.tr("Microphone")
    }
    FormCard.FormCard {
        FormCard.FormComboBoxDelegate {
            // A disconnected microphone stays selected.
            readonly property var names: [""].concat(Backend.sourceNames, Backend.source === "" || Backend.sourceNames.includes(Backend.source) ? [] : [Backend.source])

            text: Backend.tr("Input device")
            model: names.map((name, i) => i === 0 ? Backend.tr("System default") : Backend.sourceLabels[i - 1] ?? Backend.tr("%1 (not connected)").arg(name))
            currentIndex: names.indexOf(Backend.source)
            onActivated: index => {
                Backend.source = names[index];
                Backend.save();
                currentIndex = Qt.binding(() => names.indexOf(Backend.source));
            }
        }
    }

    FormCard.FormHeader {
        title: Backend.tr("Languages")
    }
    FormCard.FormCard {
        Repeater {
            model: page.allLanguages
            FormCard.FormSwitchDelegate {
                required property string modelData
                text: page.languageName(modelData)
                checked: Backend.languages.includes(modelData)
                onToggled: Backend.setLanguage(modelData, checked)
            }
        }
    }
    FormCard.FormSectionText {
        text: Backend.tr("You can mix the languages that are on. With all of them off, the language is detected.")
    }

    FormCard.FormHeader {
        title: Backend.tr("Start and end of speech")
    }
    FormCard.FormCard {
        FormCard.FormSpinBoxDelegate {
            label: Backend.tr("Silence before text is final (ms)")
            from: 0
            to: 5000
            stepSize: 100
            value: Backend.silenceMs
            textFromValue: value => value === 0 ? Backend.tr("Automatic") : value.toString()
            valueFromText: text => parseInt(text) || 0
            onValueChanged: if (value !== Backend.silenceMs) {
                Backend.silenceMs = value;
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormComboBoxDelegate {
            text: Backend.tr("End of speech")
            model: [Backend.tr("Automatic"), Backend.tr("Patient: pauses to think do not end it"), Backend.tr("Quick: a short pause ends it")]
            currentIndex: Backend.endSensitivity
            onActivated: index => {
                Backend.endSensitivity = index;
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormComboBoxDelegate {
            text: Backend.tr("Start of speech")
            model: [Backend.tr("Automatic"), Backend.tr("Less sensitive: noisy places"), Backend.tr("More sensitive: quiet voice")]
            currentIndex: Backend.startSensitivity
            onActivated: index => {
                Backend.startSensitivity = index;
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormSpinBoxDelegate {
            label: Backend.tr("Shortest speech to recognize (ms)")
            from: 0
            to: 1000
            stepSize: 20
            value: Backend.prefixPaddingMs
            textFromValue: value => value === 0 ? Backend.tr("Automatic") : value.toString()
            valueFromText: text => parseInt(text) || 0
            onValueChanged: if (value !== Backend.prefixPaddingMs) {
                Backend.prefixPaddingMs = value;
                Backend.save();
            }
        }
    }
}
