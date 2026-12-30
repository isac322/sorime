import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import sorime

FormCard.FormCardPage {
    id: page

    title: Backend.tr("Recognition")
    header: ErrorBanner {}

    readonly property var providers: JSON.parse(Backend.providers())
    readonly property var provider: providers.find(p => p.id === Backend.provider) ?? { id: "", name: "", baseUrl: "", keyPage: "", models: [], local: false }
    readonly property var settings: Backend.settings === "" ? [] : JSON.parse(Backend.settings)

    function languageName(code) {
        // Qt knows Mandarin only as "zh", and answers with the locale "C" for languages it does not know.
        const locale = Qt.locale(code.replace("cmn-", "zh-"));
        return locale.name === "C" || locale.nativeLanguageName === "" ? code : `${locale.nativeLanguageName} (${code})`;
    }

    FormCard.FormHeader {
        title: Backend.tr("Service")
    }
    FormCard.FormCard {
        FormCard.FormComboBoxDelegate {
            readonly property int saved: page.providers.findIndex(p => p.id === Backend.provider)

            text: Backend.tr("Speech recognition by")
            model: page.providers.map(p => p.name)
            currentIndex: saved
            onActivated: index => {
                forceActiveFocus();
                Backend.changeProvider(page.providers[index].id);
                currentIndex = Qt.binding(() => saved);
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormComboBoxDelegate {
            id: modelBox

            readonly property var models: page.provider.models
            readonly property int saved: models.indexOf(Backend.model)
            property bool custom: false

            text: Backend.tr("Model")
            model: models.concat(page.provider.local ? Backend.tr("Other file") : Backend.tr("Other"))
            currentIndex: custom || saved < 0 ? models.length : saved
            onActivated: index => {
                custom = index === models.length;
                if (!custom) {
                    Backend.changeModel(models[index]);
                }
                currentIndex = Qt.binding(() => custom || saved < 0 ? models.length : saved);
            }
            Connections {
                target: Backend
                function onProviderChanged() {
                    modelBox.custom = false;
                }
            }
        }
        FormCard.FormTextFieldDelegate {
            label: page.provider.local ? Backend.tr("Path of a GGUF file for transcribe.cpp") : Backend.tr("Model name")
            visible: modelBox.custom || modelBox.saved < 0
            text: Backend.model
            onEditingFinished: if (text.trim() !== "" && text.trim() !== Backend.model) {
                Backend.changeModel(text.trim());
            }
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            text: Backend.liveModel ? Backend.tr("Sorime does not know this model. It may ignore or refuse some of the settings and languages.") : Backend.tr("This model writes nothing while you speak. Text appears after each pause.")
            visible: page.provider.id !== "" && !(Backend.knownModel && Backend.liveModel)
        }

        FormCard.FormDelegateSeparator {
            visible: Backend.modelBytes > 0
        }
        FormCard.AbstractFormDelegate {
            visible: Backend.modelBytes > 0
            background: null
            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing
                ColumnLayout {
                    Controls.Label {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        text: {
                            const size = Qt.locale().formattedDataSize(Backend.modelBytes, 1, Locale.DataSizeSIFormat);
                            if (Backend.downloading) {
                                return Backend.tr("Downloading: %1 % of %2").arg(Math.floor(Backend.downloaded * 100)).arg(size);
                            }
                            return Backend.modelReady ? Backend.tr("The model is on this computer (%1).").arg(size) : Backend.tr("The model has to be downloaded once (%1).").arg(size);
                        }
                    }
                    Controls.ProgressBar {
                        Layout.fillWidth: true
                        visible: Backend.downloading
                        value: Backend.downloaded
                    }
                }
                Controls.Button {
                    text: Backend.downloading ? Backend.tr("Stop") : Backend.modelReady ? Backend.tr("Remove") : Backend.tr("Download")
                    icon.name: Backend.downloading ? "process-stop" : Backend.modelReady ? "edit-delete-remove" : "download"
                    onClicked: Backend.downloading ? Backend.stopDownload() : Backend.modelReady ? Backend.removeModel() : Backend.downloadModel()
                }
            }
        }

        FormCard.FormDelegateSeparator {
            visible: !page.provider.local
        }
        FormCard.FormPasswordFieldDelegate {
            id: keyField

            function store() {
                if (text.trim() !== "") {
                    Backend.storeKey(text);
                    clear();
                }
            }

            visible: !page.provider.local
            label: Backend.tr("API key")
            placeholderText: Backend.hasKey ? Backend.tr("Saved in the keyring. Enter another one to replace it.") : Backend.tr("Paste the key here")
            statusMessage: Backend.apiKeyCommand !== "" ? Backend.tr("The command below is used instead.") : ""
            onEditingFinished: store()
            Connections {
                target: Backend
                // A key that was not saved must not go to another provider.
                function onProviderChanged() {
                    keyField.clear();
                }
            }
        }
        FormCard.FormButtonDelegate {
            visible: !page.provider.local && Backend.hasKey
            text: Backend.tr("Remove the API key")
            icon.name: "edit-delete-remove"
            onClicked: Backend.storeKey("")
        }
        FormCard.FormButtonDelegate {
            visible: !page.provider.local && !Backend.hasKey && Backend.apiKeyCommand === ""
            text: Backend.tr("Get an API key")
            description: page.provider.keyPage
            icon.name: "internet-services"
            onClicked: Qt.openUrlExternally(page.provider.keyPage)
        }
        FormCard.FormDelegateSeparator {
            visible: !page.provider.local
        }
        FormCard.FormTextFieldDelegate {
            visible: !page.provider.local
            label: Backend.tr("Server address (base URL)")
            text: Backend.baseUrl
            placeholderText: page.provider.baseUrl
            onEditingFinished: if (text.trim() !== Backend.baseUrl) {
                Backend.baseUrl = text.trim();
                Backend.save();
            }
        }
        FormCard.FormTextFieldDelegate {
            visible: !page.provider.local
            label: Backend.tr("Command that prints the API key (optional)")
            text: Backend.apiKeyCommand
            placeholderText: "pass show speech"
            onEditingFinished: if (text !== Backend.apiKeyCommand) {
                Backend.apiKeyCommand = text;
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormButtonDelegate {
            text: Backend.testing ? Backend.tr("Testing...") : page.provider.local ? Backend.tr("Test the model") : Backend.tr("Test connection")
            description: page.provider.local ? Backend.tr("The first start on a graphics card takes longer.") : Backend.tr("Checks that the server accepts these settings.")
            icon.name: page.provider.local ? "run-build" : "network-connect"
            enabled: !Backend.testing && Backend.modelReady
            onClicked: {
                // Text fields are saved when they lose the focus.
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

    FormCard.FormSectionText {
        text: page.provider.local ? Backend.tr("Your voice stays on this computer.") : Backend.tr("While you dictate, your voice, your words and the context are sent to %1.").arg(Backend.baseUrl || page.provider.name)
        visible: page.provider.id !== ""
    }

    FormCard.FormHeader {
        title: Backend.tr("Settings of %1").arg(Backend.model.split("/").pop())
    }
    FormCard.FormCard {
        Repeater {
            model: page.settings
            SettingDelegate {}
        }
    }
    FormCard.FormSectionText {
        text: Backend.knownModel ? Backend.tr("Only what this model supports is shown. Each service keeps its own settings.") : Backend.tr("All settings of the service are shown, because it is not known which of them this model supports.")
    }

    FormCard.FormHeader {
        title: Backend.tr("Try it")
    }
    FormCard.FormCard {
        FormCard.FormTextAreaDelegate {
            id: sample

            label: Backend.tr("Dictate here")
            placeholderText: Backend.tr("Press the button below and speak.")
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormButtonDelegate {
            text: Backend.tr("Start / stop dictation")
            icon.name: "audio-input-microphone"
            onClicked: {
                sample.forceActiveFocus();
                Backend.toggleDictation();
            }
        }
    }
    FormCard.FormSectionText {
        text: Backend.tr("Changes are saved at once and apply to the next dictation.")
    }

    FormCard.FormHeader {
        title: Backend.tr("Languages you speak")
    }
    FormCard.FormCard {
        Repeater {
            model: Backend.languages
            ListEntry {
                required property string modelData

                label: page.languageName(modelData)
                onRemoved: Backend.setLanguage(modelData, false)
            }
        }
        FormCard.FormComboBoxDelegate {
            id: languageBox

            readonly property var offered: Backend.offeredLanguages.filter(code => !Backend.languages.includes(code)).map(code => ({ code: code, name: page.languageName(code) })).sort((a, b) => a.name.localeCompare(b.name))
            property bool custom: false

            text: Backend.tr("Add a language")
            // The box measures all texts of its model at once. The names would load a font for each
            // script before the page appears, so they are only in the entries, which are made when seen.
            model: offered.map(l => l.code).concat("")
            comboBoxDelegate: Controls.MenuItem {
                required property int index

                width: ListView.view?.width ?? implicitWidth
                text: languageBox.offered[index]?.name ?? Backend.tr("Other")
                highlighted: languageBox.highlightedIndex === index
            }
            currentIndex: -1
            displayText: custom ? Backend.tr("Other") : ""
            onModelChanged: Qt.callLater(() => currentIndex = -1)
            onActivated: index => {
                custom = index === offered.length;
                if (!custom) {
                    Backend.setLanguage(offered[index].code, true);
                }
                currentIndex = -1;
            }
        }
        FormCard.FormTextFieldDelegate {
            label: Backend.tr("Language code (BCP 47)")
            placeholderText: "tlh"
            visible: languageBox.custom
            onEditingFinished: if (/^[A-Za-z]{2,3}([-_][A-Za-z0-9]+)*$/.test(text.trim())) {
                Backend.setLanguage(text.trim(), true);
                clear();
                languageBox.custom = false;
            }
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            type: Kirigami.MessageType.Warning
            text: Backend.tr("This model does not recognize all of your languages, or not together: %1").arg(Backend.missingLanguages.map(page.languageName).join(", "))
            visible: Backend.missingLanguages.length > 0
        }
    }
    FormCard.FormSectionText {
        visible: Backend.missingLanguages.length === 0 && Backend.languages.length !== 1
        text: Backend.languages.length === 0 ? Backend.tr("Without a choice, the language is detected.") : Backend.oneLanguage && Backend.languages.length > 1 ? Backend.tr("You can mix these languages. This model takes no list, so it detects them.") : Backend.tr("You can mix these languages, also within a sentence.")
    }

    FormCard.FormSectionText {
        text: Backend.tr("It is not published which languages this model recognizes. Try yours above.")
        visible: Backend.unlistedLanguages && Backend.languages.length > 0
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
            // The box resets its index after it got a new model.
            onModelChanged: Qt.callLater(() => currentIndex = Qt.binding(() => names.indexOf(Backend.source)))
            onActivated: index => {
                Backend.source = names[index];
                Backend.save();
                // It may be listening for the wake word with the old one.
                Voice.apply();
                currentIndex = Qt.binding(() => names.indexOf(Backend.source));
            }
        }
    }
}
