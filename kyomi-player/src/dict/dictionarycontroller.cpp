////////////////////////////////////////////////////////////////////////////////
//
// Copyright (c) 2026 Ripose
//
// This file is part of Memento.
//
// Memento is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, version 2 of the License.
//
// Memento is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with Memento.  If not, see <https://www.gnu.org/licenses/>.
//
////////////////////////////////////////////////////////////////////////////////

#include "dict/dictionarycontroller.h"

#include <utility>

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QtConcurrentRun>

#include "util/directoryutils.h"

#ifdef MEMENTO_SYSTEM_QCORO
#include <QCoroFuture>
#else
#include <qcoro/core/qcorofuture.h>
#endif // MEMENTO_SYSTEM_QCORO

/* Begin Constructor/Deconstructor */

DictionaryController::DictionaryController(
    Settings *settings, QObject *parent) :
    Dictionary(parent),
    m_settings(settings)
{
    if (m_settings != nullptr)
    {
        m_order.clear();
        const QList<int64_t> &order = m_settings->dictionaryOrder();
        for (qsizetype i = 0; i < order.size(); ++i)
        {
            m_order.emplace(order[i], i);
        }
    }

    connect(
        m_db, &DatabaseManager::databaseReady,
        this, &DictionaryController::handleDatabaseReady,
        Qt::QueuedConnection
    );

    if (m_db->isReady())
    {
        updateDictionaries();
    }
}

void DictionaryController::handleDatabaseReady()
{
    updateDictionaries();
    if (!m_pendingSyncDir.isEmpty())
    {
        const QString dir = std::exchange(m_pendingSyncDir, QString());
        syncSharedDictionaries(dir);
    }
}

DictionaryController::~DictionaryController()
{

}

/* End Constructor/Deconstructor */
/* Begin Actions */

void DictionaryController::addDictionary(QString path)
{
    path = QUrl(path).toLocalFile();
    QFuture<int> result = QtConcurrent::run(
        &DatabaseManager::addDictionary,
        m_db,
        path
    );
    QCoro::connect(
        std::move(result),
        this,
        [this] (int ret) -> void
        {
            if (ret)
            {
                setLastError(m_db->errorCodeToString(ret));
                return;
            }
            updateDictionaries();
            writeOrder();
        }
    );
}

void DictionaryController::removeDictionary(int64_t id)
{
    QFuture<int> result = QtConcurrent::run(
        &DatabaseManager::deleteDictionary,
        m_db,
        id
    );
    QCoro::connect(
        std::move(result),
        this,
        [this] (int ret) -> void
        {
            if (ret)
            {
                setLastError(m_db->errorCodeToString(ret));
                return;
            }
            updateDictionaries();
            writeOrder();
        }
    );
}

void DictionaryController::moveDictionary(int from, int to)
{
    if (!dictionaries()->move(from, to))
    {
        return;
    }
    updateOrder();
    writeOrder();
}

void DictionaryController::syncSharedDictionaries(const QString &dirPath)
{
    if (!m_db->isReady())
    {
        m_pendingSyncDir = dirPath;
        return;
    }

    QDir dir(dirPath);
    if (!dir.exists())
    {
        return;
    }

    const QFileInfoList zipFiles = dir.entryInfoList(
        {QStringLiteral("*.zip")},
        QDir::Files | QDir::Readable,
        QDir::Name
    );
    if (zipFiles.isEmpty())
    {
        return;
    }

    const QString manifestPath =
        DirectoryUtils::getConfigDir() + QStringLiteral("synced_kyomi_dicts.json");
    QJsonObject syncedMap;
    const bool forceResync = dictionaries()->rowCount() == 0;
    if (!forceResync)
    {
        QFile f(manifestPath);
        if (f.open(QIODevice::ReadOnly))
        {
            const QJsonDocument doc = QJsonDocument::fromJson(f.readAll());
            if (doc.isObject())
            {
                syncedMap = doc.object();
            }
        }
    }

    struct PendingZip
    {
        QString fileName;
        QString filePath;
        QString fingerprint;
    };

    QList<PendingZip> pending;
    for (const QFileInfo &fi : zipFiles)
    {
        const QString fp = QStringLiteral("%1:%2")
            .arg(fi.size())
            .arg(fi.lastModified().toSecsSinceEpoch());
        if (syncedMap.value(fi.fileName()).toString() != fp)
        {
            pending.append({fi.fileName(), fi.absoluteFilePath(), fp});
        }
    }
    if (pending.isEmpty())
    {
        return;
    }

    DatabaseManager *db = m_db;
    QFuture<QJsonObject> future = QtConcurrent::run(
        [db, pending, syncedMap]() mutable -> QJsonObject
        {
            for (const PendingZip &pz : pending)
            {
                const int ret = db->addDictionary(pz.filePath);
                // ret == 0 means newly added; duplicate title errors also mean
                // the dictionary is already present in dictionaries.sqlite.
                if (ret == 0 || !db->getDictionaries().isEmpty())
                {
                    syncedMap.insert(pz.fileName, pz.fingerprint);
                }
            }
            return syncedMap;
        }
    );

    QCoro::connect(
        std::move(future),
        this,
        [this, manifestPath](const QJsonObject &updatedMap) -> void
        {
            QFile out(manifestPath);
            if (out.open(QIODevice::WriteOnly | QIODevice::Truncate))
            {
                out.write(
                    QJsonDocument(updatedMap).toJson(QJsonDocument::Compact)
                );
            }
            updateDictionaries();
            writeOrder();
        }
    );
}

/* End Actions */
/* Begin Slots */

void DictionaryController::updateDictionaries()
{
    QList<DictionaryInfo *> dicts = m_db->getDictionaries(this);
    for (DictionaryInfo *info : dicts)
    {
        connect(
            info, &DictionaryInfo::enabledChanged,
            this,
            [this, info] () { handleEnabledChanged(info); },
            Qt::QueuedConnection
        );
    }
    std::sort(
        std::begin(dicts), std::end(dicts),
        [this] (const DictionaryInfo *lhs, const DictionaryInfo *rhs) -> bool
        {
            qsizetype lhsPriority = m_order.contains(lhs->id()) ?
                m_order[lhs->id()] : std::numeric_limits<qsizetype>::max();
            qsizetype rhsPriority = m_order.contains(rhs->id()) ?
                m_order[rhs->id()] : std::numeric_limits<qsizetype>::max();
            return lhsPriority < rhsPriority;
        }
    );
    dictionaries()->setItems(std::move(dicts));
    updateOrder();
}

void DictionaryController::updateOrder()
{
    const QList<DictionaryInfo *> &dicts = dictionaries()->items();

    m_order.clear();
    for (qsizetype i = 0; i < dicts.size(); ++i)
    {
        m_order.emplace(dicts[i]->id(), i);
    }
}

void DictionaryController::writeOrder()
{
    if (m_settings == nullptr)
    {
        return;
    }

    QList<int64_t> items;
    items.reserve(m_dictionaries->items().size());
    for (const DictionaryInfo *item : m_dictionaries->items())
    {
        items.emplaceBack(item->id());
    }
    m_settings->setDictionaryOrder(items);
}

void DictionaryController::handleEnabledChanged(const DictionaryInfo *info)
{
    QFuture<int> result = QtConcurrent::run(
        info->enabled() ?
            &DatabaseManager::enableDictionary :
            &DatabaseManager::disableDictionary,
        m_db,
        info->id()
    );
    QCoro::connect(
        std::move(result),
        this,
        [this] (int ret) -> void
        {
            if (ret)
            {
                setLastError(m_db->errorCodeToString(ret));
                updateDictionaries();
                return;
            }
        }
    );
}

/* End Slots */
/* Begin Properties */

DictionaryInfoModel *DictionaryController::dictionaries() const noexcept
{
    return m_dictionaries;
}

const QString &DictionaryController::lastError() const noexcept
{
    return m_lastError;
}

void DictionaryController::setLastError(const QString &error)
{
    m_lastError = error;
    if (!m_lastError.isEmpty())
    {
        emit lastErrorChanged(m_lastError);
    }
}

/* End Properties */
