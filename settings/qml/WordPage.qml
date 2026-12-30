import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import sorime

// A wake word from the idea to its use: choose, record, train, try. One thing at a time.
Kirigami.ScrollablePage {
    id: page

    property string wordId: ""
    readonly property var word: JSON.parse(Voice.words).find(w => w.id === wordId) ?? null
    readonly property bool training: wordId !== "" && Voice.training === wordId
    readonly property var steps: [Backend.tr("Word"), Backend.tr("Voice"), Backend.tr("Training"), Backend.tr("Try")]
    property int step: 0
    // Sentences follow each other until the user pauses.
    property bool reading: false
    // Recordings with the word, then without it, then everyday talk.
    property int part: 0
    readonly property var recordings: word?.recordings ?? [0, 0, 0]
    // Without those of similar words and of everyday talk, both start a dictation too.
    readonly property var enough: [30, 30, 20]
    property var goals: enough
    readonly property int wanted: goals[part]
    readonly property int count: recordings[part]
    property int found: 0

    title: word === null ? Backend.tr("New wake word") : word.text
    header: ErrorBanner {}

    function startRecordings() {
        const [said, others, talk] = recordings;
        const both = Math.max(enough[0], said, others);
        let wanted = [both, both, Math.max(enough[2], talk)];
        // Whoever comes back with everything recorded wants more.
        if (wanted.every((goal, i) => recordings[i] === goal)) {
            wanted = wanted.map(goal => goal + 10);
        }
        goals = wanted;
        part = wanted.findIndex((goal, i) => recordings[i] < goal);
    }

    // The next part that is not complete, or the last one.
    function nextPart() {
        const next = goals.findIndex((goal, i) => i > part && recordings[i] < goal);
        part = next < 0 ? 2 : next;
    }

    onTrainingChanged: {
        if (!training && step === 2 && word !== null && word.trained && Voice.error === "") {
            step = 3;
        }
    }
    onStepChanged: {
        reading = false;
        Voice.stopRecording();
        found = 0;
        if (step === 1) {
            startRecordings();
        }
        Voice.watch(true, step === 3);
    }
    Component.onCompleted: step = word === null ? 0 : training ? 2 : word.trained ? 3 : enough.every((least, i) => recordings[i] >= least) ? 2 : 1
    Component.onDestruction: {
        Voice.stopRecording();
        Voice.watch(true, false);
    }

    Connections {
        target: Voice
        function onRecorded() {
            if (page.count >= page.wanted) {
                page.reading = false;
                page.nextPart();
            } else if (page.reading) {
                next.restart();
            }
        }
        function onRecordingProblemChanged() {
            if (Voice.recordingProblem !== "") {
                page.reading = false;
            }
        }
        function onHeard() {
            page.found++;
        }
    }
    Timer {
        id: next

        interval: 700
        onTriggered: if (page.reading) Voice.record(page.wordId, page.part)
    }

    ColumnLayout {
        spacing: Kirigami.Units.gridUnit

        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.largeSpacing

            Repeater {
                model: page.steps

                RowLayout {
                    required property int index
                    required property string modelData

                    spacing: Kirigami.Units.smallSpacing
                    opacity: index === page.step ? 1 : 0.55

                    Rectangle {
                        implicitWidth: Kirigami.Units.gridUnit * 1.3
                        implicitHeight: implicitWidth
                        radius: width / 2
                        color: index <= page.step ? Kirigami.Theme.highlightColor : Qt.alpha(Kirigami.Theme.textColor, 0.15)

                        Controls.Label {
                            anchors.centerIn: parent
                            text: index < page.step ? "✓" : index + 1
                            font: Kirigami.Theme.smallFont
                            color: index <= page.step ? Kirigami.Theme.highlightedTextColor : Kirigami.Theme.textColor
                        }
                    }
                    Controls.Label {
                        text: modelData
                        font.weight: index === page.step ? Font.DemiBold : Font.Normal
                        visible: page.width > Kirigami.Units.gridUnit * 26 || index === page.step
                    }
                }
            }
        }

        // 1: the word
        ColumnLayout {
            visible: page.step === 0
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: Kirigami.Units.gridUnit * 26
            Layout.topMargin: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.largeSpacing

            Kirigami.Heading {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                text: Backend.tr("What do you want to say?")
                wrapMode: Text.Wrap
            }
            Controls.TextField {
                id: phrase

                Layout.fillWidth: true
                font.pointSize: Kirigami.Theme.defaultFont.pointSize * 1.8
                horizontalAlignment: Text.AlignHCenter
                maximumLength: 40
                Accessible.name: Backend.tr("Wake word")
                onAccepted: if (create.enabled) create.clicked()
                Component.onCompleted: forceActiveFocus()
            }
            Controls.ComboBox {
                id: language

                readonly property var mine: Backend.languages.map(l => l.split("-")[0].replace("cmn", "zh"))

                Layout.fillWidth: true
                // The languages of the user come first.
                model: [...Voice.languages].sort((a, b) => mine.includes(b) - mine.includes(a)).map(code => ({ code: code, name: Qt.locale(code).nativeLanguageName || code }))
                textRole: "name"
                valueRole: "code"
                Accessible.name: Backend.tr("Language of the word")
            }
            Controls.Label {
                Layout.fillWidth: true
                text: Backend.tr("Good words have three or more syllables and do not occur in everyday talk. Write it the way it is spoken.")
                color: Kirigami.Theme.disabledTextColor
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
            }
            Controls.Button {
                id: create

                Layout.alignment: Qt.AlignHCenter
                highlighted: true
                enabled: phrase.text.trim().length > 1 && language.currentIndex >= 0
                text: Backend.tr("Continue")
                icon.name: "go-next-symbolic"
                onClicked: {
                    page.wordId = Voice.add(phrase.text, language.currentValue);
                    if (page.wordId !== "") {
                        page.step = 1;
                    }
                }
            }
        }

        // 2: the voice of the user
        ColumnLayout {
            visible: page.step === 1
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: Kirigami.Units.gridUnit * 30
            spacing: Kirigami.Units.largeSpacing

            Orb {
                Layout.alignment: Qt.AlignHCenter
                live: Voice.recording
                level: Voice.recordingLevel
            }
            Controls.Label {
                Layout.alignment: Qt.AlignHCenter
                visible: page.count < page.wanted
                font.weight: Font.DemiBold
                text: [Backend.tr("Part 1 of 3: with your word"), Backend.tr("Part 2 of 3: without your word"), Backend.tr("Part 3 of 3: everyday talk")][page.part]
            }
            Kirigami.Heading {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: {
                    if (page.count >= page.wanted) {
                        return Backend.tr("That is enough. Thank you!");
                    }
                    const sentence = Voice.sentence(page.wordId, page.part, page.count);
                    return page.part < 2 ? sentence.replace(", ", ",\n") : sentence;
                }
            }
            Controls.Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                visible: page.count < page.wanted
                color: Voice.recordingProblem === "" ? Kirigami.Theme.disabledTextColor : Kirigami.Theme.negativeTextColor
                text: {
                    if (Voice.recordingProblem !== "") {
                        return Voice.recordingProblem;
                    }
                    if (Voice.recording) {
                        return Backend.tr("Read it aloud in your usual voice. It goes on by itself.");
                    }
                    return [
                        Backend.tr("Vary the distance and the loudness a little, as in real use."),
                        Backend.tr("Sorime learns from these what must not start a dictation. Some of the words do not exist: read them as they are written."),
                        Backend.tr("Sorime learns from these that your voice alone must not start a dictation. Say them as you would to a friend.")
                    ][page.part];
                }
            }
            Controls.ProgressBar {
                Layout.fillWidth: true
                to: page.wanted
                value: page.count
            }
            Controls.Label {
                Layout.alignment: Qt.AlignHCenter
                text: Backend.tr("%1 of %2").arg(page.count).arg(page.wanted)
                color: Kirigami.Theme.disabledTextColor
            }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: Kirigami.Units.largeSpacing

                Controls.Button {
                    enabled: !Voice.recording && !page.reading && page.count > 0
                    text: Backend.tr("Repeat the last one")
                    icon.name: "edit-undo-symbolic"
                    onClicked: Voice.removeLastRecording(page.wordId, page.part)
                }
                Controls.Button {
                    visible: page.count < page.wanted
                    highlighted: !page.reading
                    text: page.reading ? Backend.tr("Pause") : Backend.tr("Start recording")
                    icon.name: page.reading ? "media-playback-pause-symbolic" : "media-record-symbolic"
                    onClicked: {
                        page.reading = !page.reading;
                        if (page.reading) {
                            Voice.record(page.wordId, page.part);
                        } else {
                            Voice.stopRecording();
                        }
                    }
                }
                Controls.Button {
                    enabled: !page.reading && page.count >= page.enough[page.part]
                    highlighted: page.count >= page.wanted
                    text: page.count >= page.wanted ? Backend.tr("Continue") : Backend.tr("Skip")
                    icon.name: "go-next-symbolic"
                    onClicked: {
                        if (page.part < 2) {
                            page.nextPart();
                        } else {
                            page.step = 2;
                        }
                    }
                }
            }
            Controls.Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                font: Kirigami.Theme.smallFont
                color: Kirigami.Theme.disabledTextColor
                text: Backend.tr("The recordings stay on this computer. The word is learned from your voice alone, so other people rarely start it.")
            }
        }

        // 3: the training
        ColumnLayout {
            visible: page.step === 2
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: Kirigami.Units.gridUnit * 28
            Layout.topMargin: Kirigami.Units.gridUnit
            spacing: Kirigami.Units.largeSpacing

            Kirigami.Heading {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                text: {
                    if (!page.training) {
                        return Backend.tr("Ready to train");
                    }
                    switch (Voice.stage) {
                    case "download": return Backend.tr("Downloading what the training needs");
                    case "train": return Backend.tr("Learning your word");
                    case "measure": return Backend.tr("Testing what was learned");
                    default: return Backend.tr("Starting...");
                    }
                }
            }
            Controls.ProgressBar {
                Layout.fillWidth: true
                visible: page.training
                indeterminate: Voice.stage === ""
                value: Voice.progress
            }
            Controls.Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                color: Kirigami.Theme.disabledTextColor
                text: {
                    if (!page.training) {
                        const bytes = page.step === 2 ? Voice.downloadSize(page.wordId) : 0;
                        const size = bytes > 0 ? " " + Backend.tr("Voices and models are downloaded once first (%1).").arg(Qt.locale().formattedDataSize(bytes, 1, Locale.DataSizeSIFormat)) : "";
                        return Backend.tr("Everything is computed on your graphics card, and your recordings are not uploaded.") + size;
                    }
                    const left = Voice.minutesLeft < 0 ? "" : Backend.tr("This step takes about %1 more minutes.").arg(Voice.minutesLeft) + " ";
                    return left + Backend.tr("You can close this window. Sorime tells you when it is done.");
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: Kirigami.Units.largeSpacing

                Controls.Button {
                    visible: !page.training
                    text: Backend.tr("More recordings")
                    icon.name: "go-previous-symbolic"
                    onClicked: page.step = 1
                }
                Controls.Button {
                    highlighted: !page.training
                    enabled: page.training || Voice.training === ""
                    text: page.training ? Backend.tr("Stop") : page.word?.started && !page.word?.trained ? Backend.tr("Continue the training") : Backend.tr("Start the training")
                    icon.name: page.training ? "media-playback-stop-symbolic" : "media-playback-start-symbolic"
                    onClicked: page.training ? Voice.stopTraining() : Voice.train(page.wordId)
                }
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: !page.training && Voice.training !== ""
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                text: Backend.tr("Another wake word is being trained. Wait until it is finished.")
            }
        }

        // 4: a try
        ColumnLayout {
            visible: page.step === 3
            Layout.alignment: Qt.AlignHCenter
            Layout.maximumWidth: Kirigami.Units.gridUnit * 28
            spacing: Kirigami.Units.largeSpacing

            readonly property bool inUse: Voice.chosen === page.wordId && Voice.mode === "wake"

            id: trial

            Orb {
                Layout.alignment: Qt.AlignHCenter
                live: trial.inUse && Voice.state === "listening"
                level: Voice.level
                tint: flash.running ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.highlightColor

                Timer { id: flash; interval: 900 }
                Connections {
                    target: Voice
                    function onHeard() { flash.restart(); }
                }
            }
            Kirigami.Heading {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: trial.inUse ? Backend.tr("Say “%1” a few times").arg(page.word?.text ?? "") : Backend.tr("“%1” is ready").arg(page.word?.text ?? "")
            }
            Controls.Label {
                Layout.fillWidth: true
                visible: trial.inUse
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                color: Kirigami.Theme.disabledTextColor
                text: Backend.tr("Heard: %1. No dictation starts here.").arg(page.found)
            }
            Controls.Label {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                text: {
                    const w = page.word?.trained?.measured;
                    if (!w) {
                        return "";
                    }
                    return [
                        Backend.tr("Found in %1 of %2 tests with your voice").arg(w.own_found).arg(w.own_total),
                        Backend.tr("Started by something else you said in %1 of %2 tests").arg(w.others_found).arg(w.others_total),
                        // Older trainings did not test it.
                        w.talk_total > 0 ? Backend.tr("Started by your everyday talk in %1 of %2 tests").arg(w.talk_found).arg(w.talk_total) : "",
                        Backend.tr("False alarms: %1 in %2 hours").arg(w.false_alarms).arg(w.hours.toFixed(1))
                    ].filter(line => line !== "").join("\n");
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: Kirigami.Units.largeSpacing

                Controls.Button {
                    text: Backend.tr("Improve it")
                    icon.name: "media-record-symbolic"
                    onClicked: page.step = 1
                }
                Controls.Button {
                    highlighted: true
                    text: trial.inUse ? Backend.tr("Done") : Backend.tr("Use this word")
                    icon.name: "checkmark-symbolic"
                    onClicked: {
                        if (trial.inUse) {
                            applicationWindow().pageStack.pop();
                        } else {
                            Voice.choose(page.wordId);
                            Voice.chooseMode("wake");
                        }
                    }
                }
            }
        }
    }
}
