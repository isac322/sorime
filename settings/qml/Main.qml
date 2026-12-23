import QtQuick
import org.kde.kirigami as Kirigami
import sorime

Kirigami.ApplicationWindow {
    id: root

    title: Backend.tr("Sorime Settings")
    width: Kirigami.Units.gridUnit * 46
    height: Kirigami.Units.gridUnit * 36
    minimumWidth: Kirigami.Units.gridUnit * 20
    minimumHeight: Kirigami.Units.gridUnit * 20

    property string currentPage: "GeneralPage"

    function open(page) {
        if (currentPage !== page) {
            currentPage = page;
            pageStack.replace(Qt.resolvedUrl(page + ".qml"));
        }
    }

    pageStack.initialPage: Qt.resolvedUrl("GeneralPage.qml")
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.ToolBar

    globalDrawer: Kirigami.GlobalDrawer {
        modal: !root.wideScreen
        width: Kirigami.Units.gridUnit * 11
        actions: [
            Kirigami.Action {
                text: Backend.tr("General")
                icon.name: "configure"
                checked: root.currentPage === "GeneralPage"
                onTriggered: root.open("GeneralPage")
            },
            Kirigami.Action {
                text: Backend.tr("Recognition")
                icon.name: "audio-input-microphone"
                checked: root.currentPage === "RecognitionPage"
                onTriggered: root.open("RecognitionPage")
            },
            Kirigami.Action {
                text: Backend.tr("Dictionary")
                icon.name: "accessories-dictionary"
                checked: root.currentPage === "DictionaryPage"
                onTriggered: root.open("DictionaryPage")
            }
        ]
    }

    onActiveChanged: if (active) Backend.reload()
    // Text fields are saved when they lose the focus.
    onClosing: contentItem.forceActiveFocus()

    Component.onCompleted: Backend.reload()
}
