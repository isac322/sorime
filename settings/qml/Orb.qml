import QtQuick
import org.kde.kirigami as Kirigami

// The microphone at a glance: rings that move with the voice while it is on, a plain disc while it is off.
Item {
    id: root

    property bool live: false
    property real level: 0
    property string icon: "audio-input-microphone-symbolic"
    property color tint: Kirigami.Theme.highlightColor

    // The rings may reach beyond it.
    implicitWidth: Kirigami.Units.gridUnit * 6
    implicitHeight: implicitWidth

    Repeater {
        model: 3

        Rectangle {
            required property int index

            anchors.centerIn: parent
            width: core.width * (1 + (index + 1) * (0.14 + 0.24 * (root.live ? root.level : 0)))
            height: width
            radius: width / 2
            color: root.tint
            opacity: root.live ? 0.20 - index * 0.055 : 0
            Behavior on width { NumberAnimation { duration: 120 + 60 * index; easing.type: Easing.OutCubic } }
            Behavior on opacity { NumberAnimation { duration: Kirigami.Units.longDuration } }
        }
    }

    Rectangle {
        id: core

        anchors.centerIn: parent
        width: root.width * 0.72
        height: width
        radius: width / 2
        color: root.live ? root.tint : Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, 0.1)
        Behavior on color { ColorAnimation { duration: Kirigami.Units.longDuration } }

        Kirigami.Icon {
            anchors.centerIn: parent
            width: parent.width * 0.44
            height: width
            source: root.icon
            isMask: true
            color: root.live ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.disabledTextColor
        }
    }
}
