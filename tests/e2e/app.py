"""A full-screen window with two text fields and a password field.

Prints a line of JSON for every change: what the fields contain, the text at the cursor that is not
final yet, and which field has the focus.
"""

import json
import sys

from PySide6.QtCore import Qt
from PySide6.QtWidgets import QApplication, QLineEdit, QTextEdit, QVBoxLayout, QWidget


def report(*_):
    focus = next((i for i, f in enumerate(fields) if f.hasFocus() and window.isActiveWindow()), None)
    texts = [f.text() if isinstance(f, QLineEdit) else f.toPlainText() for f in fields]
    centers = [f.geometry().center().toTuple() for f in fields]
    state = {"text": texts, "interim": [f.interim for f in fields], "focus": focus, "centers": centers}
    print(json.dumps(state), flush=True)


class Observed:
    interim = ""

    def inputMethodEvent(self, event):
        self.interim = event.preeditString()
        super().inputMethodEvent(event)
        report()

    def focusInEvent(self, event):
        super().focusInEvent(event)
        report()

    def focusOutEvent(self, event):
        super().focusOutEvent(event)
        report()


class Text(Observed, QTextEdit):
    pass


class Password(Observed, QLineEdit):
    pass


app = QApplication(sys.argv)
window = QWidget(windowTitle=sys.argv[1])
fields = [Text(), Text(), Password(echoMode=QLineEdit.EchoMode.Password)]
# Qt turns input methods off for passwords. Browsers and GTK leave them on and say that it is a password.
fields[2].setAttribute(Qt.WidgetAttribute.WA_InputMethodEnabled)
layout = QVBoxLayout(window)
for field in fields:
    layout.addWidget(field)
    field.textChanged.connect(report)
fields[0].setPlainText(sys.argv[2])
window.showFullScreen()
fields[0].setFocus()
app.exec()
