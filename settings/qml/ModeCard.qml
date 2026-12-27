import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// One of the two ways to start a dictation, with what speaks for and against it.
Controls.AbstractButton {
    id: root

    property string summary
    // Lists of { icon, text }.
    property var facts: []
    property string microphone
    property bool alwaysOn: false

    checkable: true
    autoExclusive: true
    padding: Kirigami.Units.gridUnit * 1.25
    Accessible.role: Accessible.RadioButton
    Accessible.name: text + ". " + summary

    background: Kirigami.ShadowedRectangle {
        Kirigami.Theme.colorSet: Kirigami.Theme.View
        Kirigami.Theme.inherit: false
        radius: Kirigami.Units.cornerRadius * 2
        color: root.checked ? Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.highlightColor, 0.08) : Kirigami.Theme.backgroundColor
        border.width: root.checked || root.visualFocus ? 2 : 1
        border.color: root.checked || root.visualFocus || root.hovered ? Kirigami.Theme.highlightColor : Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, 0.18)
        Behavior on color { ColorAnimation { duration: Kirigami.Units.shortDuration } }
    }

    contentItem: ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing

            Kirigami.Icon {
                source: root.icon.name
                implicitWidth: Kirigami.Units.iconSizes.medium
                implicitHeight: implicitWidth
                isMask: true
                color: root.checked ? Kirigami.Theme.highlightColor : Kirigami.Theme.textColor
            }
            Kirigami.Heading {
                Layout.fillWidth: true
                text: root.text
                level: 2
                wrapMode: Text.Wrap
            }
            Kirigami.Icon {
                source: "checkmark-symbolic"
                implicitWidth: Kirigami.Units.iconSizes.small
                implicitHeight: implicitWidth
                isMask: true
                color: Kirigami.Theme.highlightColor
                opacity: root.checked ? 1 : 0
            }
        }
        Controls.Label {
            Layout.fillWidth: true
            text: root.summary
            wrapMode: Text.Wrap
        }

        // The difference that matters most stands out.
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: microphoneRow.implicitHeight + Kirigami.Units.largeSpacing * 2
            radius: Kirigami.Units.cornerRadius
            color: Qt.alpha(root.alwaysOn ? Kirigami.Theme.neutralTextColor : Kirigami.Theme.positiveTextColor, 0.12)

            RowLayout {
                id: microphoneRow

                anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: Kirigami.Units.largeSpacing }
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    source: root.alwaysOn ? "audio-input-microphone-symbolic" : "microphone-sensitivity-muted-symbolic"
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                    isMask: true
                    color: root.alwaysOn ? Kirigami.Theme.neutralTextColor : Kirigami.Theme.positiveTextColor
                }
                Controls.Label {
                    Layout.fillWidth: true
                    text: root.microphone
                    font.weight: Font.DemiBold
                    wrapMode: Text.Wrap
                }
            }
        }

        Repeater {
            model: root.facts

            RowLayout {
                required property var modelData

                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Layout.alignment: Qt.AlignTop
                    source: modelData.icon
                    implicitWidth: Kirigami.Units.iconSizes.small
                    implicitHeight: implicitWidth
                    isMask: true
                    color: Kirigami.Theme.disabledTextColor
                }
                Controls.Label {
                    Layout.fillWidth: true
                    text: modelData.text
                    wrapMode: Text.Wrap
                }
            }
        }
        Item { Layout.fillHeight: true }
    }
}
