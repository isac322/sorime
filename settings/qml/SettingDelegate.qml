import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigamiaddons.formcard as FormCard
import sorime

// The control for one setting of the catalog.
ColumnLayout {
    id: root

    required property var modelData
    required property int index
    // Null: decided by the server.
    readonly property var value: modelData.value ?? null

    function change(value) {
        Backend.changeSetting(modelData.key, JSON.stringify(value));
    }

    Layout.fillWidth: true
    spacing: 0

    FormCard.FormDelegateSeparator {
        visible: root.index > 0
    }
    Loader {
        Layout.fillWidth: true
        sourceComponent: ({ "switch": toggle, "choice": choice, "number": number, "text": line })[root.modelData.kind]
    }
    Controls.Label {
        // Switches show the hint themselves.
        visible: root.modelData.hint !== "" && root.modelData.kind !== "switch"
        Layout.fillWidth: true
        Layout.leftMargin: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
        Layout.rightMargin: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
        Layout.bottomMargin: Kirigami.Units.largeSpacing
        text: root.modelData.hint
        color: Kirigami.Theme.disabledTextColor
        font: Kirigami.Theme.smallFont
        wrapMode: Text.Wrap
    }

    Component {
        id: toggle
        FormCard.FormSwitchDelegate {
            text: root.modelData.label
            description: root.modelData.hint
            checked: root.value ?? root.modelData.default
            onToggled: root.change(checked)
        }
    }
    Component {
        id: choice
        FormCard.FormComboBoxDelegate {
            text: root.modelData.label
            model: root.modelData.labels
            currentIndex: Math.max(0, root.modelData.values.indexOf(root.value))
            onActivated: index => root.change(root.modelData.values[index] || null)
        }
    }
    Component {
        id: number
        FormCard.FormSpinBoxDelegate {
            readonly property int factor: Math.pow(10, root.modelData.decimals)
            // One step below the smallest value stands for the default.
            readonly property int automatic: Math.round((root.modelData.min - root.modelData.step) * factor)

            label: root.modelData.label
            from: automatic
            to: Math.round(root.modelData.max * factor)
            stepSize: Math.round(root.modelData.step * factor)
            value: root.value === null ? automatic : Math.round(root.value * factor)
            textFromValue: value => value <= automatic ? Backend.tr("Automatic") : (value / factor).toFixed(root.modelData.decimals)
            valueFromText: text => {
                const number = parseFloat(text);
                return isNaN(number) ? automatic : Math.round(number * factor);
            }
            onValueModified: root.change(value <= automatic ? null : value / factor)
        }
    }
    Component {
        id: line
        FormCard.FormTextFieldDelegate {
            label: root.modelData.label
            text: root.value ?? ""
            onEditingFinished: if (text.trim() !== (root.value ?? "")) {
                root.change(text.trim() || null);
            }
        }
    }
}
