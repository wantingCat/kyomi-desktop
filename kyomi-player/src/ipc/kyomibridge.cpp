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

#include <algorithm>
#include <QColor>
#include <QCoreApplication>
#include <QFont>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonValue>
#include <QSet>
#include <QSettings>

#include "dict/dictionarycontroller.h"
#include "setting/settings.h"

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
    Settings *settings,
    QObject *parent) :
    QObject(parent),
    m_settings(settings),
    m_socket(new QLocalSocket(this)),
    m_reconnectTimer(new QTimer(this))
{
    {
        QSettings qset;
        qset.beginGroup(QStringLiteral("kyomi"));
        m_skipOpedButton = qset.value(QStringLiteral("skipOpedButton"), true).toBool();
        m_autoSkipOped = qset.value(QStringLiteral("autoSkipOped"), false).toBool();
        m_watchedThreshold = std::clamp(
            qset.value(QStringLiteral("watchedThreshold"), 0.85).toDouble(),
            0.5,
            1.0
        );
        m_ankiEnabled = qset.value(QStringLiteral("ankiEnabled"), false).toBool();
        qset.endGroup();
    }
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

double KyomiBridge::opStart() const noexcept
{
    return m_opStart;
}

double KyomiBridge::opEnd() const noexcept
{
    return m_opEnd;
}

double KyomiBridge::edStart() const noexcept
{
    return m_edStart;
}

double KyomiBridge::edEnd() const noexcept
{
    return m_edEnd;
}

bool KyomiBridge::skipOpedButton() const noexcept
{
    return m_skipOpedButton;
}

bool KyomiBridge::autoSkipOped() const noexcept
{
    return m_autoSkipOped;
}

double KyomiBridge::watchedThreshold() const noexcept
{
    return m_watchedThreshold;
}

bool KyomiBridge::ankiEnabled() const noexcept
{
    return m_ankiEnabled;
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

double KyomiBridge::ankiNoteId(const Term *term, int rev) const
{
    Q_UNUSED(rev);
    if (!term)
    {
        return 0.0;
    }
    const auto it = m_wordStates.constFind(
        makeTermKey(term->expression(), term->reading())
    );
    return it != m_wordStates.constEnd()
        ? static_cast<double>(it->ankiNoteId)
        : 0.0;
}

bool KyomiBridge::isMiningAnki(const Term *term, int rev) const
{
    Q_UNUSED(rev);
    if (!term)
    {
        return false;
    }
    const auto it = m_wordStates.constFind(
        makeTermKey(term->expression(), term->reading())
    );
    return it != m_wordStates.constEnd() && it->ankiMining;
}

void KyomiBridge::updatePlaybackSnapshot(
    const QString &videoPath,
    double posSec,
    double subStartSec,
    double subEndSec,
    qint64 audioTrackIdx)
{
    if (!videoPath.isEmpty())
    {
        m_lastVideoPath = videoPath;
    }
    if (posSec >= 0.0)
    {
        m_lastPosSec = posSec;
    }
    m_lastSubStartSec = subStartSec;
    m_lastSubEndSec = subEndSec;
    if (audioTrackIdx > 0)
    {
        m_lastAudioTrackIdx = audioTrackIdx;
    }
}

void KyomiBridge::mineToAnki(const Term *term, const QString &sentence)
{
    if (!term || !connected() || !m_ankiEnabled || term->expression().isEmpty())
    {
        return;
    }

    const QString key = makeTermKey(term->expression(), term->reading());
    WordEntryState &local = m_wordStates[key];
    if (local.ankiMining)
    {
        return;
    }
    local.ankiMining = true;
    ++m_revision;
    emit wordStatusesChanged();

    const QString matched = term->clozeBody().isEmpty()
        ? term->expression()
        : term->clozeBody();

    QJsonObject msg;
    msg.insert(QStringLiteral("event"), QStringLiteral("mine_to_anki"));
    msg.insert(QStringLiteral("requestId"), m_nextRequestId++);
    msg.insert(QStringLiteral("expression"), term->expression());
    msg.insert(QStringLiteral("reading"), term->reading());
    msg.insert(QStringLiteral("matched"), matched);
    msg.insert(QStringLiteral("sentence"), sentence);
    msg.insert(QStringLiteral("videoPath"), m_lastVideoPath);
    msg.insert(QStringLiteral("posSec"), m_lastPosSec);
    if (m_lastSubStartSec >= 0.0)
    {
        msg.insert(QStringLiteral("subStartSec"), m_lastSubStartSec);
    }
    if (m_lastSubEndSec > 0.0)
    {
        msg.insert(QStringLiteral("subEndSec"), m_lastSubEndSec);
    }
    if (m_lastAudioTrackIdx > 0)
    {
        msg.insert(QStringLiteral("audioTrackIdx"), m_lastAudioTrackIdx);
    }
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
    if (m_lastSubStartSec >= 0.0)
    {
        msg.insert(QStringLiteral("subStartSec"), m_lastSubStartSec);
    }
    if (m_lastSubEndSec > 0.0)
    {
        msg.insert(QStringLiteral("subEndSec"), m_lastSubEndSec);
    }
    if (m_lastAudioTrackIdx > 0)
    {
        msg.insert(QStringLiteral("audioTrackIdx"), m_lastAudioTrackIdx);
    }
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
    if (m_lastSubStartSec >= 0.0)
    {
        msg.insert(QStringLiteral("subStartSec"), m_lastSubStartSec);
    }
    if (m_lastSubEndSec > 0.0)
    {
        msg.insert(QStringLiteral("subEndSec"), m_lastSubEndSec);
    }
    if (m_lastAudioTrackIdx > 0)
    {
        msg.insert(QStringLiteral("audioTrackIdx"), m_lastAudioTrackIdx);
    }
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

void KyomiBridge::updatePlayerSetting(const QString &key, const QString &value)
{
    if (!connected() || key.isEmpty())
    {
        return;
    }
    QJsonObject msg;
    msg.insert(QStringLiteral("event"), QStringLiteral("update_player_setting"));
    msg.insert(QStringLiteral("key"), key);
    msg.insert(QStringLiteral("value"), value);
    sendJsonMessage(msg);
}

void KyomiBridge::openKyomiSettings(const QString &tab)
{
    if (!connected())
    {
        return;
    }
    QJsonObject msg;
    msg.insert(QStringLiteral("event"), QStringLiteral("open_kyomi_settings"));
    msg.insert(QStringLiteral("tab"), tab.isEmpty() ? QStringLiteral("player") : tab);
    sendJsonMessage(msg);
}

void KyomiBridge::applyPlayerSettings(const QJsonObject &s)
{
    if (s.isEmpty())
    {
        return;
    }

    bool skipChanged = false;
    if (s.contains(QStringLiteral("skipOpedButton")))
    {
        const bool v = s.value(QStringLiteral("skipOpedButton")).toBool(true);
        if (m_skipOpedButton != v)
        {
            m_skipOpedButton = v;
            skipChanged = true;
        }
    }
    if (s.contains(QStringLiteral("autoSkipOped")))
    {
        const bool v = s.value(QStringLiteral("autoSkipOped")).toBool(false);
        if (m_autoSkipOped != v)
        {
            m_autoSkipOped = v;
            skipChanged = true;
        }
    }
    if (skipChanged)
    {
        QSettings qset;
        qset.beginGroup(QStringLiteral("kyomi"));
        qset.setValue(QStringLiteral("skipOpedButton"), m_skipOpedButton);
        qset.setValue(QStringLiteral("autoSkipOped"), m_autoSkipOped);
        qset.endGroup();
        emit skipSettingsChanged();
    }

    if (s.contains(QStringLiteral("watchedThreshold")))
    {
        const double v = std::clamp(
            s.value(QStringLiteral("watchedThreshold")).toDouble(0.85),
            0.5,
            1.0
        );
        if (!qFuzzyCompare(m_watchedThreshold, v))
        {
            m_watchedThreshold = v;
            QSettings qset;
            qset.beginGroup(QStringLiteral("kyomi"));
            qset.setValue(QStringLiteral("watchedThreshold"), m_watchedThreshold);
            qset.endGroup();
            emit watchedThresholdChanged();
        }
    }

    if (s.contains(QStringLiteral("ankiEnabled")))
    {
        const bool v = s.value(QStringLiteral("ankiEnabled")).toBool(false);
        if (m_ankiEnabled != v)
        {
            m_ankiEnabled = v;
            QSettings qset;
            qset.beginGroup(QStringLiteral("kyomi"));
            qset.setValue(QStringLiteral("ankiEnabled"), m_ankiEnabled);
            qset.endGroup();
            emit ankiSettingsChanged();
        }
    }

    if (!m_settings)
    {
        return;
    }

    bool settingsChanged = false;

    if (s.contains(QStringLiteral("subFont")))
    {
        const QString fam = s.value(QStringLiteral("subFont")).toString().trimmed();
        const QString targetFam = fam.isEmpty() ? QStringLiteral("Noto Sans JP") : fam;
        QFont f = m_settings->interfaceSubtitleFont();
        if (f.family() != targetFam)
        {
            f.setFamily(targetFam);
            m_settings->setInterfaceSubtitleFont(f);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("subScale")))
    {
        const double v = std::clamp(s.value(QStringLiteral("subScale")).toDouble(0.05), 0.02, 0.12);
        if (!qFuzzyCompare(m_settings->interfaceSubtitleScale(), v))
        {
            m_settings->setInterfaceSubtitleScale(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("subOffset")))
    {
        const double v = std::clamp(s.value(QStringLiteral("subOffset")).toDouble(0.025), 0.0, 0.25);
        if (!qFuzzyCompare(m_settings->interfaceSubtitleOffset() + 1.0, v + 1.0))
        {
            m_settings->setInterfaceSubtitleOffset(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("subStroke")))
    {
        const double v = std::clamp(s.value(QStringLiteral("subStroke")).toDouble(11.0), 0.0, 25.0);
        if (!qFuzzyCompare(m_settings->interfaceSubtitleStroke() + 1.0, v + 1.0))
        {
            m_settings->setInterfaceSubtitleStroke(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("subBgAlpha")))
    {
        const int alpha = std::clamp(s.value(QStringLiteral("subBgAlpha")).toInt(0), 0, 220);
        const QColor target(11, 13, 20, alpha);
        if (m_settings->interfaceSubtitleBackground() != target)
        {
            m_settings->setInterfaceSubtitleBackground(target);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("furigana")))
    {
        const bool v = s.value(QStringLiteral("furigana")).toBool(false);
        if (m_settings->searchSubtitleFurigana() != v)
        {
            m_settings->setSearchSubtitleFurigana(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("furiganaRatio")))
    {
        const double v = std::clamp(s.value(QStringLiteral("furiganaRatio")).toDouble(0.42), 0.25, 0.65);
        if (!qFuzzyCompare(m_settings->interfaceSubtitleFuriganaRatio(), v))
        {
            m_settings->setInterfaceSubtitleFuriganaRatio(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("subAutoPause")))
    {
        const bool v = s.value(QStringLiteral("subAutoPause")).toBool(false);
        if (m_settings->behaviorSubtitlePause() != v)
        {
            m_settings->setBehaviorSubtitlePause(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("subCursorShow")))
    {
        const bool v = s.value(QStringLiteral("subCursorShow")).toBool(false);
        if (m_settings->behaviorSubtitleCursorShow() != v)
        {
            m_settings->setBehaviorSubtitleCursorShow(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("lookupMethod")))
    {
        const QString m = s.value(QStringLiteral("lookupMethod")).toString();
        const Setting::SearchMethod target =
            m == QStringLiteral("modifier")
                ? Setting::SearchMethodModifier
                : Setting::SearchMethodHover;
        if (m_settings->searchMethod() != target)
        {
            m_settings->setSearchMethod(target);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("lookupDelay")))
    {
        const int v = std::clamp(s.value(QStringLiteral("lookupDelay")).toInt(250), 0, 1000);
        if (m_settings->searchDelay() != v)
        {
            m_settings->setSearchDelay(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("pauseOnHover")))
    {
        const bool v = s.value(QStringLiteral("pauseOnHover")).toBool(true);
        if (m_settings->searchPauseOnHover() != v)
        {
            m_settings->setSearchPauseOnHover(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("popupWidth")))
    {
        const int v = std::clamp(s.value(QStringLiteral("popupWidth")).toInt(440), 300, 700);
        if (m_settings->interfacePopupWidth() != v)
        {
            m_settings->setInterfacePopupWidth(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("popupHeight")))
    {
        const int v = std::clamp(s.value(QStringLiteral("popupHeight")).toInt(320), 220, 600);
        if (m_settings->interfacePopupHeight() != v)
        {
            m_settings->setInterfacePopupHeight(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("glossaryStyle")))
    {
        const QString gs = s.value(QStringLiteral("glossaryStyle")).toString();
        const Setting::GlossaryStyle target =
            gs == QStringLiteral("line")
                ? Setting::GlossaryStyleLineBreak
                : (gs == QStringLiteral("pipe")
                       ? Setting::GlossaryStylePipe
                       : Setting::GlossaryStyleBullet);
        if (m_settings->searchGlossaryStyle() != target)
        {
            m_settings->setSearchGlossaryStyle(target);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("previewThumbs")))
    {
        const bool v = s.value(QStringLiteral("previewThumbs")).toBool(true);
        if (m_settings->behaviorOscPreviewThumbnails() != v)
        {
            m_settings->setBehaviorOscPreviewThumbnails(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("oscDuration")))
    {
        const int v = std::clamp(s.value(QStringLiteral("oscDuration")).toInt(2000), 750, 6000);
        if (m_settings->behaviorOscDuration() != v)
        {
            m_settings->setBehaviorOscDuration(v);
            settingsChanged = true;
        }
    }
    if (s.contains(QStringLiteral("autoFit")))
    {
        const bool v = s.value(QStringLiteral("autoFit")).toBool(false);
        if (m_settings->behaviorAutoFit() != v)
        {
            m_settings->setBehaviorAutoFit(v);
            settingsChanged = true;
        }
    }

    // Always dock Transcript & Dictionary Search cleanly beside the video (never detached pop-out windows)
    if (m_settings->interfaceSearchWindow())
    {
        m_settings->setInterfaceSearchWindow(false);
        settingsChanged = true;
    }
    if (m_settings->interfaceSubtitleListWindow())
    {
        m_settings->setInterfaceSubtitleListWindow(false);
        settingsChanged = true;
    }
    if (settingsChanged)
    {
        m_settings->write();
    }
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
        // Reset previous episode's OP/ED skip windows until fresh skip_times arrive
        m_opStart = -1.0;
        m_opEnd = -1.0;
        m_edStart = -1.0;
        m_edEnd = -1.0;
        emit skipTimesChanged();
        emit sessionChanged();

        if (obj.contains(QStringLiteral("playerSettings")))
        {
            applyPlayerSettings(obj.value(QStringLiteral("playerSettings")).toObject());
        }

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

        if (obj.contains(QStringLiteral("ankiMinedMap")))
        {
            const QJsonObject mined = obj.value(QStringLiteral("ankiMinedMap")).toObject();
            bool anyUpdated = false;
            for (auto it = mined.constBegin(); it != mined.constEnd(); ++it)
            {
                const qint64 noteId = static_cast<qint64>(it.value().toInteger(0));
                if (noteId > 0)
                {
                    WordEntryState &st = m_wordStates[it.key()];
                    if (st.ankiNoteId != noteId)
                    {
                        st.ankiNoteId = noteId;
                        anyUpdated = true;
                    }
                }
            }
            if (anyUpdated)
            {
                ++m_revision;
                emit wordStatusesChanged();
            }
        }
    }
    else if (type == QStringLiteral("update_settings"))
    {
        applyPlayerSettings(obj.value(QStringLiteral("playerSettings")).toObject());
    }
    else if (type == QStringLiteral("skip_times"))
    {
        m_opStart = obj.value(QStringLiteral("opStart")).toDouble(-1.0);
        m_opEnd = obj.value(QStringLiteral("opEnd")).toDouble(-1.0);
        m_edStart = obj.value(QStringLiteral("edStart")).toDouble(-1.0);
        m_edEnd = obj.value(QStringLiteral("edEnd")).toDouble(-1.0);
        emit skipTimesChanged();
    }
    else if (type == QStringLiteral("word_status"))
    {
        const QString expr = obj.value(QStringLiteral("expression")).toString();
        const QString read = obj.value(QStringLiteral("reading")).toString();
        if (!expr.isEmpty())
        {
            WordEntryState &state = m_wordStates[makeTermKey(expr, read)];
            state.status = obj.value(QStringLiteral("status")).toString();
            state.lookupCount = obj.value(
                QStringLiteral("lookupCount")
            ).toInt(0);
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
    else if (type == QStringLiteral("anki_mine_result"))
    {
        const QString expr = obj.value(QStringLiteral("expression")).toString();
        const QString read = obj.value(QStringLiteral("reading")).toString();
        const bool ok = obj.value(QStringLiteral("ok")).toBool(false);
        const qint64 noteId = static_cast<qint64>(
            obj.value(QStringLiteral("noteId")).toInteger(0)
        );
        const QString toast = obj.value(QStringLiteral("toast")).toString();
        if (!expr.isEmpty())
        {
            WordEntryState &state = m_wordStates[makeTermKey(expr, read)];
            state.ankiMining = false;
            if (ok && noteId > 0)
            {
                state.ankiNoteId = noteId;
            }
            ++m_revision;
            emit wordStatusesChanged();
        }
        if (!toast.isEmpty())
        {
            emit osdToastRequested(toast);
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
