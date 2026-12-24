import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import sorime

FormCard.FormCardPage {
    title: Backend.tr("Dictionary")
    header: ErrorBanner {}

    component InputRow: RowLayout {
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
    }

    component Entry: FormCard.AbstractFormDelegate {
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

    FormCard.FormHeader {
        title: Backend.tr("Your words")
    }
    FormCard.FormCard {
        InputRow {
            Controls.TextField {
                id: word
                Layout.fillWidth: true
                placeholderText: Backend.tr("For example: Kubernetes, PostgreSQL")
                onAccepted: addWord.clicked()
            }
            Controls.Button {
                id: addWord
                text: Backend.tr("Add")
                icon.name: "list-add"
                enabled: word.text.trim() !== ""
                onClicked: {
                    full.visible = !Backend.addWords(word.text);
                    if (!full.visible) {
                        word.clear();
                    }
                    word.forceActiveFocus();
                }
            }
        }
        Repeater {
            model: Backend.vocabulary
            Entry {
                required property string modelData
                required property int index
                label: modelData
                onRemoved: Backend.removeWord(index)
            }
        }
    }
    Kirigami.InlineMessage {
        id: full
        Layout.fillWidth: true
        Layout.margins: Kirigami.Units.largeSpacing
        type: Kirigami.MessageType.Error
        text: Backend.tr("The list is limited to 1,000 words.")
    }
    FormCard.FormSectionText {
        text: {
            const count = Backend.tr("Words in the list: %1").arg(Backend.vocabulary.length);
            if (Backend.wordLimit === 0) {
                return Backend.tr("The chosen model does not use this list. Replacements work with every model.") + " " + count;
            }
            const use = Backend.vocabulary.length > Backend.wordLimit ? Backend.tr("The chosen model gets only the first %1 words.").arg(Backend.wordLimit) : Backend.tr("Add only names and terms that are often recognized wrong.");
            return use + " " + count;
        }
    }

    FormCard.FormHeader {
        title: Backend.tr("Replacements")
    }
    FormCard.FormCard {
        InputRow {
            Controls.TextField {
                id: from
                Layout.fillWidth: true
                placeholderText: Backend.tr("Wrong text (post gray)")
                onAccepted: to.forceActiveFocus()
            }
            Controls.Label {
                text: "→"
            }
            Controls.TextField {
                id: to
                Layout.fillWidth: true
                placeholderText: Backend.tr("Correct text (Postgres)")
                onAccepted: addRule.clicked()
            }
            Controls.Button {
                id: addRule
                text: Backend.tr("Add")
                icon.name: "list-add"
                enabled: from.text.trim() !== ""
                onClicked: if (Backend.addReplacement(from.text, to.text)) {
                    from.clear();
                    to.clear();
                    from.forceActiveFocus();
                }
            }
        }
        Repeater {
            model: Backend.replacementFrom
            Entry {
                required property string modelData
                required property int index
                label: modelData + "  →  " + (Backend.replacementTo[index] || Backend.tr("(removed)"))
                onRemoved: Backend.removeReplacement(index)
            }
        }
    }
    FormCard.FormSectionText {
        text: Backend.tr("Corrects text that is still wrong with the word list, right before it is entered. Latin letters match in any case and only as whole words.")
    }
}
