import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import sorime

// A line of a list, with a button that removes it.
FormCard.AbstractFormDelegate {
    id: entry

    property string label
    signal removed

    background: null
    contentItem: RowLayout {
        Controls.Label {
            Layout.fillWidth: true
            text: entry.label
            textFormat: Text.PlainText
            elide: Text.ElideRight
        }
        Controls.ToolButton {
            icon.name: "edit-delete-remove"
            text: Backend.tr("Remove")
            display: Controls.AbstractButton.IconOnly
            Controls.ToolTip.text: text
            Controls.ToolTip.visible: hovered
            onClicked: entry.removed()
        }
    }
}
