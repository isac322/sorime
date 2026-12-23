#pragma once

#include <QKeySequence>
#include <QList>
#include <QString>

inline QList<qint32> keyCodes(const QString &text)
{
    QList<qint32> codes;
    const auto sequence = QKeySequence::fromString(text, QKeySequence::NativeText);
    for (int i = 0; i < sequence.count(); ++i)
        codes.append(sequence[i].toCombined());
    return codes;
}

inline QString keyText(qint32 code)
{
    return code ? QKeySequence(code).toString(QKeySequence::NativeText) : QString();
}
