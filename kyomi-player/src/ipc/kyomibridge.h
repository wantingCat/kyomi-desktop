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

public:
    explicit KyomiBridge(
        DictionaryController *dictController,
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

signals:
    void connectedChanged();
    void windowVisibleChanged();
    void activateWindowRequested();
    void sessionChanged();
    void trackedFormsChanged();
    void wordStatusesChanged();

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
    };

    void parseCliArguments(DictionaryController *dictController);
    void processJsonLine(const QByteArray &line);
    void sendJsonMessage(const QJsonObject &obj);
    static QString makeTermKey(const QString &expression, const QString &reading);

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

    QHash<QString, WordEntryState> m_wordStates;
    int m_revision{0};
    double m_lastPosSec{0.0};

    QString m_lastLookupDedupKey;
    QElapsedTimer m_lastLookupTimer;
};
