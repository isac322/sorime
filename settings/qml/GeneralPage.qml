import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import org.kde.kquickcontrols as KQuickControls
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
            id: methodBox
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
        title: Backend.tr("Shortcut")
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
                    id: keys
                    objectName: "shortcut"
                    multiKeyShortcutsAllowed: false
                    onKeySequenceModified: Backend.changeShortcut("" + keySequence)

                    function show() {
                        keySequence = Backend.shortcut;
                    }
                    Component.onCompleted: show()
                    Connections {
                        target: Backend
                        function onShortcutChanged() {
                            keys.show();
                        }
                    }
                }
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
