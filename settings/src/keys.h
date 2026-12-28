#pragma once

#include <QKeySequence>
#include <QString>

inline qint32 keyCode(const QString &text)
{
    const auto sequence = QKeySequence::fromString(text, QKeySequence::NativeText);
    return sequence.isEmpty() ? 0 : sequence[0].toCombined();
}

inline QString keyText(qint32 code)
{
    return code ? QKeySequence(code).toString(QKeySequence::NativeText) : QString();
}
