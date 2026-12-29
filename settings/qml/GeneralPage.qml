import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import sorime

FormCard.FormCardPage {
    title: Backend.tr("General")
    header: ErrorBanner {}

    Kirigami.InlineMessage {
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.largeSpacing
        type: Kirigami.MessageType.Warning
        text: Backend.tr("Dictation is not connected to KWin, so dictated text cannot be entered. Your input method keeps working once it is connected.")
        visible: !Backend.inputMethodReady
        actions: Kirigami.Action {
            text: Backend.tr("Connect")
            onTriggered: Backend.activateProxy()
        }
    }

    FormCard.FormHeader {
        title: Backend.tr("Input method")
    }
    FormCard.FormCard {
        FormCard.FormComboBoxDelegate {
            // Empty for the detected one. A chosen one that is not installed any more stays selected.
            readonly property bool gone: Backend.inputMethod !== "" && !Backend.inputMethodIds.includes(Backend.inputMethod)
            readonly property var ids: [""].concat(Backend.inputMethodIds, gone ? [Backend.inputMethod] : [])
            readonly property int saved: ids.indexOf(Backend.inputMethod)

            text: Backend.tr("Input method for the keyboard")
            model: [Backend.detectedInputMethod === "" ? Backend.tr("Detected: none installed") : Backend.tr("Detected: %1").arg(Backend.detectedInputMethod)].concat(Backend.inputMethodNames, gone ? Backend.tr("%1 (not installed)").arg(Backend.inputMethod) : [])
            currentIndex: saved
            // The box resets its index after it got a new model.
            onModelChanged: Qt.callLater(() => currentIndex = Qt.binding(() => saved))
            onActivated: index => {
                Backend.changeInputMethod(ids[index]);
                currentIndex = Qt.binding(() => saved);
            }
        }
    }

    FormCard.FormHeader {
        title: Backend.tr("Behavior")
    }
    FormCard.FormCard {
        FormCard.FormSwitchDelegate {
            text: Backend.tr("Show text while speaking")
            description: Backend.tr("When off, only final text is entered, each time you pause.")
            checked: Backend.interim
            onToggled: {
                Backend.interim = checked;
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormSwitchDelegate {
            text: Backend.tr("Notify on start and stop")
            description: Backend.tr("Errors are always shown.")
            checked: Backend.notifications
            onToggled: {
                Backend.notifications = checked;
                Backend.save();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormSwitchDelegate {
            text: Backend.tr("Blink in the system tray while dictating")
            description: Backend.tr("A red dot blinks on the icon, over a microphone after the wake word and over a keyboard after the shortcut. The icon is there only while the wake word is in use.")
            checked: Backend.blink
            onToggled: {
                Backend.blink = checked;
                Backend.save();
                Voice.apply();
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormSwitchDelegate {
            text: Backend.tr("Keep the screen unlocked while dictating")
            checked: Backend.keepAwake
            onToggled: {
                Backend.keepAwake = checked;
                Backend.save();
            }
        }
    }

    FormCard.FormSectionText {
        text: Backend.tr("Changes are saved at once and apply to the next dictation.")
    }
}
