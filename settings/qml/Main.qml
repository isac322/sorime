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

    property string currentPage: ""

    function open(page) {
        if (currentPage !== page || pageStack.depth > 1) {
            currentPage = page;
            pageStack.clear();
            pageStack.push(Qt.resolvedUrl(page + ".qml"));
        }
    }

    // The two modes side by side, over the current page.
    function compare() {
        pageStack.push(Qt.resolvedUrl("WelcomePage.qml")).done.connect(() => pageStack.pop());
    }

    // One page at a time, also in a wide window.
    pageStack.columnView.columnResizeMode: Kirigami.ColumnView.SingleColumn
    // A page can be read only after it has slid in, for 400 ms by default.
    pageStack.columnView.scrollDuration: Kirigami.Units.shortDuration

    globalDrawer: Kirigami.GlobalDrawer {
        modal: !root.wideScreen
        drawerOpen: root.wideScreen && root.currentPage !== ""
        handleVisible: modal && root.currentPage !== ""
        width: Kirigami.Units.gridUnit * 11
        actions: [
            Kirigami.Action {
                text: Backend.tr("Dictation")
                icon.name: "go-home"
                checked: root.currentPage === "HomePage"
                onTriggered: root.open("HomePage")
            },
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

    onActiveChanged: {
        if (active) {
            Backend.reload();
            Voice.reload();
        }
    }
    // Text fields are saved when they lose the focus.
    onClosing: contentItem.forceActiveFocus()

    Component.onCompleted: {
        Backend.reload();
        Voice.reload();
        if (Voice.mode === "") {
            pageStack.push(Qt.resolvedUrl("WelcomePage.qml")).done.connect(() => open("HomePage"));
        } else {
            open("HomePage");
        }
    }
}
