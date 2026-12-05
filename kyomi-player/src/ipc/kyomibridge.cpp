////////////////////////////////////////////////////////////////////////////////
//
// Copyright (c) 2026 Ripose / Kyomi Contributors
//
// Modified for Kyomi Player (2026-12-04):
// Two-way Immersion RPC client (--kyomi-rpc) and shared dictionary sync
// (--kyomi-dict-dir) bridging Kyomi Desktop with kyomi-player.
//
// This file is part of Memento / Kyomi Player.
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, version 2 of the License.
//
////////////////////////////////////////////////////////////////////////////////

#include "ipc/kyomibridge.h"

#include <QCoreApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonValue>
#include <QSet>

#include "dict/dictionarycontroller.h"

namespace
{

QString flattenYomitanNode(const QJsonValue &val)
{
    if (val.isString())
    {
        return val.toString();
    }
    if (val.isArray())
    {
        QStringList parts;
        const QJsonArray arr = val.toArray();
        parts.reserve(arr.size());
        for (const QJsonValue &child : arr)
        {
            const QString s = flattenYomitanNode(child);
            if (!s.isEmpty())
            {
                parts.append(s);
            }
        }
        return parts.join(QString());
    }
    if (val.isObject())
    {
        const QJsonObject obj = val.toObject();
        const QString tag = obj.value(QStringLiteral("tag")).toString();
        if (tag == QStringLiteral("rt") || tag == QStringLiteral("rp"))
        {
            return QString();
        }
        if (obj.contains(QStringLiteral("text")))
        {
            return obj.value(QStringLiteral("text")).toString();
        }
        if (obj.contains(QStringLiteral("content")))
        {
            const QString inner = flattenYomitanNode(
                obj.value(QStringLiteral("content"))
            );
            if (tag == QStringLiteral("li") ||
                tag == QStringLiteral("div") ||
                tag == QStringLiteral("p"))
            {
                return inner.trimmed() + QLatin1Char('\n');
            }
            return inner;
        }
    }
    return QString();
}

QJsonArray serializeFurigana(const Term *term)
{
    QJsonArray out;
    if (!term)
    {
        return out;
    }
    for (const FuriganaUtils::Pair &pair : term->furigana())
    {
        QJsonObject seg;
        seg.insert(QStringLiteral("text"), pair.surface);
        if (!pair.reading.isEmpty() && pair.reading != pair.surface)
        {
            seg.insert(QStringLiteral("reading"), pair.reading);
        }
        else
        {
            seg.insert(QStringLiteral("reading"), QJsonValue::Null);
        }
        out.append(seg);
    }
    return out;
}

QJsonArray serializeGlossaries(const Term *term)
{
    QJsonArray out;
    if (!term)
    {
        return out;
    }
    QSet<QString> seen;
    for (const TermDefinition *def : term->definitions())
    {
        if (!def)
        {
            continue;
        }
        for (const QJsonValue &entry : def->glossary())
        {
            QString flat = flattenYomitanNode(entry).trimmed();
            flat.replace(QLatin1String("\n\n"), QLatin1String("\n"));
            if (!flat.isEmpty() && !seen.contains(flat))
            {
                seen.insert(flat);
                out.append(flat);
                if (out.size() >= 12)
                {
                    return out;
                }
            }
        }
    }
    return out;
}

QJsonArray serializePitches(const Term *term)
{
    QJsonArray out;
    if (!term)
    {
        return out;
    }
    for (const Pitch *pitch : term->pitches())
    {
        if (!pitch)
        {
            continue;
        }
        const QString reading = pitch->mora().join(QString());
        for (int pos : pitch->positions())
        {
            QJsonObject item;
            item.insert(QStringLiteral("reading"), reading);
            item.insert(QStringLiteral("downstep"), pos);
            out.append(item);
        }
    }
    return out;
}

QJsonArray serializeFrequencies(const Term *term)
{
    QJsonArray out;
    if (!term)
    {
        return out;
    }
    QSet<QString> seen;
    for (const Frequency *freq : term->frequencies())
    {
        if (!freq || freq->frequency().isEmpty())
        {
            continue;
        }
        const QString dictName = freq->dictionaryInfo()
            ? freq->dictionaryInfo()->name()
            : QString();
        const QString badge = dictName.isEmpty()
            ? freq->frequency()
            : QStringLiteral("%1: %2").arg(dictName, freq->frequency());
        if (!seen.contains(badge))
        {
            seen.insert(badge);
            out.append(badge);
        }
    }
    return out;
}

QString serializePosTags(const Term *term)
{
    if (!term)
    {
        return QString();
    }
    QStringList names;
    QSet<QString> seen;
    for (const Tag *tag : term->tags())
    {
        if (tag && !tag->name().isEmpty() && !seen.contains(tag->name()))
        {
            seen.insert(tag->name());
            names.append(tag->name());
        }
    }
    for (const TermDefinition *def : term->definitions())
    {
        if (!def)
        {
            continue;
        }
        for (const Tag *tag : def->tags())
        {
            if (tag && !tag->name().isEmpty() && !seen.contains(tag->name()))
            {
                seen.insert(tag->name());
                names.append(tag->name());
            }
        }
    }
    return names.join(QStringLiteral(", "));
}

} // namespace

KyomiBridge::KyomiBridge(
    DictionaryController *dictController,
    QObject *parent) :
    QObject(parent),
    m_socket(new QLocalSocket(this)),
    m_reconnectTimer(new QTimer(this))
{
    connect(
        m_socket, &QLocalSocket::connected,
        this, &KyomiBridge::handleConnected
    );
    connect(
        m_socket, &QLocalSocket::disconnected,
        this, &KyomiBridge::handleDisconnected
    );
    connect(
        m_socket, &QLocalSocket::readyRead,
        this, &KyomiBridge::handleReadyRead
    );

    m_reconnectTimer->setSingleShot(true);
    m_reconnectTimer->setInterval(150);
    connect(
        m_reconnectTimer, &QTimer::timeout,
        this, &KyomiBridge::tryConnectRpc
    );

    parseCliArguments(dictController);
    if (!m_rpcAddress.isEmpty())
    {
        tryConnectRpc();
    }
}

bool KyomiBridge::connected() const noexcept
{
    return m_socket && m_socket->state() == QLocalSocket::ConnectedState;
}

bool KyomiBridge::standby() const noexcept
{
    return m_standby;
}

bool KyomiBridge::windowVisible() const noexcept
{
    return m_windowVisible;
}

qint64 KyomiBridge::anilistId() const noexcept
{
    return m_anilistId;
}

const QString &KyomiBridge::epKey() const noexcept
{
    return m_epKey;
}

const QString &KyomiBridge::showTitle() const noexcept
{
    return m_showTitle;
}

bool KyomiBridge::hasNextEpisode() const noexcept
{
    return m_hasNextEpisode;
}

const QStringList &KyomiBridge::trackedForms() const noexcept
{
    return m_trackedForms;
}

int KyomiBridge::revision() const noexcept
{
    return m_revision;
}

QString KyomiBridge::makeTermKey(
    const QString &expression,
    const QString &reading)
{
    return expression + QLatin1Char('|') + reading;
}

QString KyomiBridge::wordStatus(const Term *term, int rev) const
{
    Q_UNUSED(rev);
    if (!term)
    {
        return QString();
    }
    const auto it = m_wordStates.constFind(
        makeTermKey(term->expression(), term->reading())
    );
    return it != m_wordStates.constEnd() ? it->status : QString();
}

int KyomiBridge::lookupCount(const Term *term, int rev) const
{
    Q_UNUSED(rev);
    if (!term)
    {
        return 0;
    }
    const auto it = m_wordStates.constFind(
        makeTermKey(term->expression(), term->reading())
    );
    return it != m_wordStates.constEnd() ? it->lookupCount : 0;
}

void KyomiBridge::recordLookup(
    const Term *term,
    const QString &sentence,
    double posSec)
{
    if (!term || !connected() || term->expression().isEmpty())
    {
        return;
    }

    if (posSec > 0.0)
    {
        m_lastPosSec = posSec;
    }

    const QString dedupKey = QStringLiteral("%1|%2|%3").arg(
        term->expression(),
        term->reading(),
        sentence
    );
    if (m_lastLookupDedupKey == dedupKey &&
        m_lastLookupTimer.isValid() &&
        m_lastLookupTimer.elapsed() < 800)
    {
        return;
    }
    m_lastLookupDedupKey = dedupKey;
    m_lastLookupTimer.restart();

    const QString matched = term->clozeBody().isEmpty()
        ? term->expression()
        : term->clozeBody();

    QJsonObject msg;
    msg.insert(QStringLiteral("event"), QStringLiteral("word_lookup"));
    msg.insert(QStringLiteral("requestId"), m_nextRequestId++);
    msg.insert(QStringLiteral("expression"), term->expression());
    msg.insert(QStringLiteral("reading"), term->reading());
    msg.insert(QStringLiteral("matched"), matched);
    msg.insert(QStringLiteral("sentence"), sentence);
    msg.insert(QStringLiteral("posSec"), posSec);
    msg.insert(QStringLiteral("furigana"), serializeFurigana(term));
    msg.insert(QStringLiteral("glossaries"), serializeGlossaries(term));
    msg.insert(QStringLiteral("pitches"), serializePitches(term));
    msg.insert(QStringLiteral("frequencies"), serializeFrequencies(term));
    msg.insert(QStringLiteral("posTags"), serializePosTags(term));
    if (m_anilistId > 0)
    {
        msg.insert(QStringLiteral("anilistId"), m_anilistId);
    }
    if (!m_epKey.isEmpty())
    {
        msg.insert(QStringLiteral("epKey"), m_epKey);
    }
    sendJsonMessage(msg);
}

void KyomiBridge::setWordStatus(
    const Term *term,
    const QString &status,
    const QString &sentence,
    double posSec)
{
    if (!term || !connected() || term->expression().isEmpty())
    {
        return;
    }

    const QString key = makeTermKey(term->expression(), term->reading());
    WordEntryState &local = m_wordStates[key];
    local.status = status;
    if (local.lookupCount <= 0)
    {
        local.lookupCount = 1;
    }
    ++m_revision;
    emit wordStatusesChanged();

    const QString matched = term->clozeBody().isEmpty()
        ? term->expression()
        : term->clozeBody();

    const double effectivePos = posSec > 0.0 ? posSec : m_lastPosSec;

    QJsonObject msg;
    msg.insert(QStringLiteral("event"), QStringLiteral("set_word_status"));
    msg.insert(QStringLiteral("requestId"), m_nextRequestId++);
    msg.insert(QStringLiteral("expression"), term->expression());
    msg.insert(QStringLiteral("reading"), term->reading());
    msg.insert(QStringLiteral("status"), status);
    msg.insert(QStringLiteral("matched"), matched);
    msg.insert(QStringLiteral("sentence"), sentence);
    msg.insert(QStringLiteral("posSec"), effectivePos);
    msg.insert(QStringLiteral("furigana"), serializeFurigana(term));
    msg.insert(QStringLiteral("glossaries"), serializeGlossaries(term));
    msg.insert(QStringLiteral("pitches"), serializePitches(term));
    msg.insert(QStringLiteral("frequencies"), serializeFrequencies(term));
    msg.insert(QStringLiteral("posTags"), serializePosTags(term));
    if (m_anilistId > 0)
    {
        msg.insert(QStringLiteral("anilistId"), m_anilistId);
    }
    if (!m_epKey.isEmpty())
    {
        msg.insert(QStringLiteral("epKey"), m_epKey);
    }
    sendJsonMessage(msg);
}

void KyomiBridge::requestNextEpisode()
{
    if (!connected())
    {
        return;
    }
    QJsonObject msg;
    msg.insert(QStringLiteral("event"), QStringLiteral("next_episode"));
    msg.insert(QStringLiteral("requestId"), m_nextRequestId++);
    sendJsonMessage(msg);
}

void KyomiBridge::parseCliArguments(DictionaryController *dictController)
{
    const QStringList args = QCoreApplication::arguments();
    QString dictDir;
    for (int i = 1; i < args.size(); ++i)
    {
        const QString &arg = args.at(i);
        if (arg.startsWith(QStringLiteral("--kyomi-rpc=")))
        {
            m_rpcAddress = arg.mid(
                sizeof("--kyomi-rpc=") - 1
            ).trimmed();
        }
        else if (arg.startsWith(QStringLiteral("--kyomi-dict-dir=")))
        {
            dictDir = arg.mid(
                sizeof("--kyomi-dict-dir=") - 1
            ).trimmed();
        }
        else if (arg == QStringLiteral("--kyomi-standby"))
        {
            m_standby = true;
            m_windowVisible = false;
        }
    }

    if (dictController && !dictDir.isEmpty())
    {
        dictController->syncSharedDictionaries(dictDir);
    }
}

void KyomiBridge::tryConnectRpc()
{
    if (m_rpcAddress.isEmpty() || connected())
    {
        return;
    }
    if (m_socket->state() == QLocalSocket::ConnectingState)
    {
        return;
    }

    ++m_connectAttempts;
    m_socket->connectToServer(m_rpcAddress);
    if (m_socket->state() != QLocalSocket::ConnectedState &&
        m_connectAttempts < 15)
    {
        m_reconnectTimer->start();
    }
}

void KyomiBridge::handleConnected()
{
    m_connectAttempts = 0;
    m_reconnectTimer->stop();
    emit connectedChanged();
}

void KyomiBridge::handleDisconnected()
{
    emit connectedChanged();
}

void KyomiBridge::handleReadyRead()
{
    m_readBuffer.append(m_socket->readAll());
    while (true)
    {
        const qsizetype nl = m_readBuffer.indexOf('\n');
        if (nl < 0)
        {
            break;
        }
        const QByteArray line = m_readBuffer.left(nl).trimmed();
        m_readBuffer.remove(0, nl + 1);
        if (!line.isEmpty())
        {
            processJsonLine(line);
        }
    }
}

void KyomiBridge::processJsonLine(const QByteArray &line)
{
    QJsonParseError err{};
    const QJsonDocument doc = QJsonDocument::fromJson(line, &err);
    if (err.error != QJsonParseError::NoError || !doc.isObject())
    {
        return;
    }

    const QJsonObject obj = doc.object();
    const QString type = obj.value(QStringLiteral("type")).toString();

    if (type == QStringLiteral("session_init"))
    {
        m_anilistId = static_cast<qint64>(
            obj.value(QStringLiteral("anilistId")).toInteger(0)
        );
        m_epKey = obj.value(QStringLiteral("epKey")).toString();
        m_showTitle = obj.value(QStringLiteral("showTitle")).toString();
        m_hasNextEpisode = obj.value(
            QStringLiteral("hasNextEpisode")
        ).toBool(false);
        emit sessionChanged();

        if (obj.value(QStringLiteral("activateWindow")).toBool(false))
        {
            if (!m_windowVisible)
            {
                m_windowVisible = true;
                emit windowVisibleChanged();
            }
            emit activateWindowRequested();
        }

        if (obj.contains(QStringLiteral("trackedForms")))
        {
            QStringList forms;
            const QJsonArray arr = obj.value(
                QStringLiteral("trackedForms")
            ).toArray();
            forms.reserve(arr.size());
            for (const QJsonValue &v : arr)
            {
                const QString s = v.toString();
                if (!s.isEmpty())
                {
                    forms.append(s);
                }
            }
            if (m_trackedForms != forms)
            {
                m_trackedForms = std::move(forms);
                emit trackedFormsChanged();
            }
        }
    }
    else if (type == QStringLiteral("word_status"))
    {
        const QString expr = obj.value(QStringLiteral("expression")).toString();
        const QString read = obj.value(QStringLiteral("reading")).toString();
        if (!expr.isEmpty())
        {
            WordEntryState state;
            state.status = obj.value(QStringLiteral("status")).toString();
            state.lookupCount = obj.value(
                QStringLiteral("lookupCount")
            ).toInt(0);
            m_wordStates.insert(makeTermKey(expr, read), state);
            ++m_revision;
            emit wordStatusesChanged();
        }

        if (obj.contains(QStringLiteral("trackedForms")))
        {
            QStringList forms;
            const QJsonArray arr = obj.value(
                QStringLiteral("trackedForms")
            ).toArray();
            forms.reserve(arr.size());
            for (const QJsonValue &v : arr)
            {
                const QString s = v.toString();
                if (!s.isEmpty())
                {
                    forms.append(s);
                }
            }
            if (m_trackedForms != forms)
            {
                m_trackedForms = std::move(forms);
                emit trackedFormsChanged();
            }
        }
        else if (obj.value(QStringLiteral("status")).toString() ==
                 QStringLiteral("learning"))
        {
            // Ask for refreshed tracked surface forms when a new word becomes learning
            QJsonObject req;
            req.insert(
                QStringLiteral("event"),
                QStringLiteral("get_tracked_forms")
            );
            req.insert(QStringLiteral("requestId"), m_nextRequestId++);
            sendJsonMessage(req);
        }
    }
    else if (type == QStringLiteral("tracked_forms"))
    {
        QStringList forms;
        const QJsonArray arr = obj.value(
            QStringLiteral("trackedForms")
        ).toArray();
        forms.reserve(arr.size());
        for (const QJsonValue &v : arr)
        {
            const QString s = v.toString();
            if (!s.isEmpty())
            {
                forms.append(s);
            }
        }
        if (m_trackedForms != forms)
        {
            m_trackedForms = std::move(forms);
            emit trackedFormsChanged();
        }
    }
}

void KyomiBridge::sendJsonMessage(const QJsonObject &obj)
{
    if (!connected())
    {
        return;
    }
    QByteArray payload = QJsonDocument(obj).toJson(QJsonDocument::Compact);
    payload.append('\n');
    m_socket->write(payload);
    m_socket->flush();
}
