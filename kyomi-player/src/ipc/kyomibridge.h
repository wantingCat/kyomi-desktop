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

#pragma once

#include <QElapsedTimer>
#include <QHash>
#include <QLocalSocket>
#include <QObject>
#include <QString>
#include <QStringList>
#include <QTimer>

#include "dict/data/term.h"

class DictionaryController;
class Settings;

/**
 * @brief Bridges kyomi-player with Kyomi Desktop over Named Pipe / Unix Socket
 * (--kyomi-rpc) and synchronizes shared Yomitan .zip dictionaries
 * (--kyomi-dict-dir).
 */
class KyomiBridge : public QObject
{
    Q_OBJECT

    Q_PROPERTY(bool connected READ connected NOTIFY connectedChanged)
    Q_PROPERTY(bool standby READ standby CONSTANT)
    Q_PROPERTY(bool windowVisible READ windowVisible NOTIFY windowVisibleChanged)
    Q_PROPERTY(qint64 anilistId READ anilistId NOTIFY sessionChanged)
    Q_PROPERTY(QString epKey READ epKey NOTIFY sessionChanged)
    Q_PROPERTY(QString showTitle READ showTitle NOTIFY sessionChanged)
    Q_PROPERTY(bool hasNextEpisode READ hasNextEpisode NOTIFY sessionChanged)
    Q_PROPERTY(QStringList trackedForms READ trackedForms NOTIFY trackedFormsChanged)
    Q_PROPERTY(int revision READ revision NOTIFY wordStatusesChanged)
    Q_PROPERTY(double opStart READ opStart NOTIFY skipTimesChanged)
    Q_PROPERTY(double opEnd READ opEnd NOTIFY skipTimesChanged)
    Q_PROPERTY(double edStart READ edStart NOTIFY skipTimesChanged)
    Q_PROPERTY(double edEnd READ edEnd NOTIFY skipTimesChanged)
    Q_PROPERTY(bool skipOpedButton READ skipOpedButton NOTIFY skipSettingsChanged)
    Q_PROPERTY(bool autoSkipOped READ autoSkipOped NOTIFY skipSettingsChanged)
    Q_PROPERTY(double watchedThreshold READ watchedThreshold NOTIFY watchedThresholdChanged)
    Q_PROPERTY(bool ankiEnabled READ ankiEnabled NOTIFY ankiSettingsChanged)

public:
    explicit KyomiBridge(
        DictionaryController *dictController,
        Settings *settings = nullptr,
        QObject *parent = nullptr);
    ~KyomiBridge() override = default;

    [[nodiscard]] bool connected() const noexcept;
    [[nodiscard]] bool standby() const noexcept;
    [[nodiscard]] bool windowVisible() const noexcept;
    [[nodiscard]] qint64 anilistId() const noexcept;
    [[nodiscard]] const QString &epKey() const noexcept;
    [[nodiscard]] const QString &showTitle() const noexcept;
    [[nodiscard]] bool hasNextEpisode() const noexcept;
    [[nodiscard]] const QStringList &trackedForms() const noexcept;
    [[nodiscard]] int revision() const noexcept;
    [[nodiscard]] double opStart() const noexcept;
    [[nodiscard]] double opEnd() const noexcept;
    [[nodiscard]] double edStart() const noexcept;
    [[nodiscard]] double edEnd() const noexcept;
    [[nodiscard]] bool skipOpedButton() const noexcept;
    [[nodiscard]] bool autoSkipOped() const noexcept;
    [[nodiscard]] double watchedThreshold() const noexcept;
    [[nodiscard]] bool ankiEnabled() const noexcept;

    /**
     * @brief Get the Kyomi status ("learning", "known", "ignored", or "")
     * for a dictionary Term. Pass `revision` from QML to create a reactive
     * property binding.
     */
    Q_INVOKABLE QString wordStatus(const Term *term, int rev = 0) const;

    /**
     * @brief Get the recorded lookup count for a dictionary Term.
     */
    Q_INVOKABLE int lookupCount(const Term *term, int rev = 0) const;

    /**
     * @brief Get the linked Anki note ID (> 0 if already mined) for a Term.
     */
    Q_INVOKABLE double ankiNoteId(const Term *term, int rev = 0) const;

    /**
     * @brief Whether a background Anki mine request is currently in-flight for a Term.
     */
    Q_INVOKABLE bool isMiningAnki(const Term *term, int rev = 0) const;

    /**
     * @brief Capture the latest playback & subtitle cue timing snapshot right before
     * a lookup or Anki mine so Kyomi Desktop can clip exact scene screenshots & audio.
     */
    Q_INVOKABLE void updatePlaybackSnapshot(
        const QString &videoPath,
        double posSec,
        double subStartSec,
        double subEndSec,
        qint64 audioTrackIdx);

    /**
     * @brief Trigger 1-click asynchronous background Anki card mining via Kyomi Desktop.
     */
    Q_INVOKABLE void mineToAnki(const Term *term, const QString &sentence);

    /**
     * @brief Record an automatic word lookup when a subtitle word is hovered.
     */
    Q_INVOKABLE void recordLookup(
        const Term *term,
        const QString &sentence,
        double posSec);

    /**
     * @brief Set a word's status ("learning", "known", or "ignored") from the
     * dictionary popup pill bar.
     */
    Q_INVOKABLE void setWordStatus(
        const Term *term,
        const QString &status,
        const QString &sentence,
        double posSec);

    /**
     * @brief Ask Kyomi Desktop to load the next episode in the current window.
     */
    Q_INVOKABLE void requestNextEpisode();

    /**
     * @brief Sync a player quick-tweak change back to Kyomi Desktop's SQLite settings.
     */
    Q_INVOKABLE void updatePlayerSetting(const QString &key, const QString &value);

    /**
     * @brief Focus Kyomi Desktop and open its Settings page on the requested tab.
     */
    Q_INVOKABLE void openKyomiSettings(const QString &tab = QStringLiteral("player"));

signals:
    void connectedChanged();
    void windowVisibleChanged();
    void activateWindowRequested();
    void sessionChanged();
    void trackedFormsChanged();
    void wordStatusesChanged();
    void skipTimesChanged();
    void skipSettingsChanged();
    void watchedThresholdChanged();
    void ankiSettingsChanged();
    void osdToastRequested(const QString &text);

private slots:
    void tryConnectRpc();
    void handleReadyRead();
    void handleConnected();
    void handleDisconnected();

private:
    struct WordEntryState
    {
        QString status;
        int lookupCount{0};
        qint64 ankiNoteId{0};
        bool ankiMining{false};
    };

    void parseCliArguments(DictionaryController *dictController);
    void processJsonLine(const QByteArray &line);
    void applyPlayerSettings(const QJsonObject &obj);
    void sendJsonMessage(const QJsonObject &obj);
    static QString makeTermKey(const QString &expression, const QString &reading);

    Settings *m_settings{nullptr};
    QLocalSocket *m_socket{nullptr};
    QTimer *m_reconnectTimer{nullptr};
    QByteArray m_readBuffer;
    QString m_rpcAddress;
    int m_connectAttempts{0};
    qint64 m_nextRequestId{1};

    qint64 m_anilistId{0};
    QString m_epKey;
    QString m_showTitle;
    bool m_hasNextEpisode{false};
    bool m_standby{false};
    bool m_windowVisible{true};
    QStringList m_trackedForms;

    double m_opStart{-1.0};
    double m_opEnd{-1.0};
    double m_edStart{-1.0};
    double m_edEnd{-1.0};
    bool m_skipOpedButton{true};
    bool m_autoSkipOped{false};
    double m_watchedThreshold{0.85};
    bool m_ankiEnabled{false};

    QHash<QString, WordEntryState> m_wordStates;
    int m_revision{0};
    QString m_lastVideoPath;
    double m_lastPosSec{0.0};
    double m_lastSubStartSec{-1.0};
    double m_lastSubEndSec{-1.0};
    qint64 m_lastAudioTrackIdx{0};

    QString m_lastLookupDedupKey;
    QElapsedTimer m_lastLookupTimer;
};
