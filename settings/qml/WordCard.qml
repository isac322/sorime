import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import sorime

// A wake word in the collection. A click on a trained one puts it into use.
FormCard.AbstractFormDelegate {
    id: root

    required property var word
    readonly property bool chosen: Voice.chosen === word.id
    readonly property bool training: Voice.training === word.id

    signal opened
    signal removed

    onClicked: word.trained ? Voice.choose(word.id) : opened()
    Accessible.role: Accessible.RadioButton
    Accessible.name: word.text
    Accessible.checked: chosen
    Accessible.onPressAction: clicked()

    contentItem: RowLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.Icon {
            source: root.chosen ? "checkmark-symbolic" : root.word.trained ? "audio-input-microphone-symbolic" : "document-edit-symbolic"
            implicitWidth: Kirigami.Units.iconSizes.small
            implicitHeight: implicitWidth
            isMask: true
            color: root.chosen ? Kirigami.Theme.highlightColor : Kirigami.Theme.disabledTextColor
        }
        ColumnLayout {
            spacing: 0

            Controls.Label {
                Layout.fillWidth: true
                text: root.word.text
                textFormat: Text.PlainText
                font.weight: root.chosen ? Font.DemiBold : Font.Normal
                elide: Text.ElideRight
            }
            Controls.Label {
                Layout.fillWidth: true
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
                wrapMode: Text.Wrap
                text: {
                    if (root.training) {
                        return Backend.tr("Training: %1 %").arg(Math.floor(Voice.progress * 100));
                    }
                    if (!root.word.trained) {
                        return Backend.tr("Not trained yet. Recordings: %1").arg(root.word.recordings[0]);
                    }
                    return Backend.tr("Found in %1 of %2 tests with your voice").arg(root.word.trained.measured.own_found).arg(root.word.trained.measured.own_total);
                }
            }
            Controls.ProgressBar {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.smallSpacing
                visible: root.training
                value: Voice.progress
            }
        }
        Controls.ToolButton {
            icon.name: root.word.trained ? "configure-symbolic" : "go-next-symbolic"
            text: root.word.trained ? Backend.tr("Improve or try") : Backend.tr("Continue")
            display: Controls.AbstractButton.IconOnly
            Controls.ToolTip.text: text
            Controls.ToolTip.visible: hovered
            onClicked: root.opened()
        }
        Controls.ToolButton {
            icon.name: "edit-delete-symbolic"
            text: Backend.tr("Remove")
            display: Controls.AbstractButton.IconOnly
            Controls.ToolTip.text: text
            Controls.ToolTip.visible: hovered
            onClicked: root.removed()
        }
    }
}
