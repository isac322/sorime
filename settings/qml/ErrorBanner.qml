import QtQuick
import org.kde.kirigami as Kirigami
import sorime

Kirigami.InlineMessage {
    position: Kirigami.InlineMessage.Position.Header
    type: Kirigami.MessageType.Error
    text: Backend.error || Voice.error
    visible: text !== ""
}
