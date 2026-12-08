////////////////////////////////////////////////////////////////////////////////
//
// Copyright (c) 2024 Ripose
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

#include "dict/mecabquerygenerator.h"

#include <QDebug>
#include <QDir>
#include <QFile>
#include <QtGlobal>

#include "util/utils.h"

/* Begin Constructor */

MeCabQueryGenerator::MeCabQueryGenerator()
{
    /* Defer loading IPAdic until the first dictionary lookup so startup stays fast. */
    const QString dicrc = DirectoryUtils::getMecabDictionary() + QStringLiteral("ipadic/dicrc");
    m_available = QFile::exists(dicrc);
}

std::shared_ptr<MeCab::Tagger> MeCabQueryGenerator::ensureTagger() const
{
    std::call_once(m_initOnce, [this]() {
        m_tagger = MeCabUtils::sharedTagger();
        if (m_tagger == nullptr)
        {
            qWarning("Could not create MeCab::Tagger: %s", MeCab::getTaggerError());
        }
    });
    return m_tagger;
}

/* End Constructor */
/* Begin Query Generator */

std::vector<SearchQuery> MeCabQueryGenerator::generateQueries(
    const QString &text) const
{
    if (!valid() || text.isEmpty())
    {
        return {};
    }

    auto tagger = ensureTagger();
    if (!tagger)
    {
        return {};
    }

    std::unique_ptr<MeCab::Lattice> lattice(MeCab::createLattice());
    QByteArray textArr = text.toUtf8();
    lattice->set_sentence(textArr);
    if (!tagger->parse(lattice.get()))
    {
        qWarning("Cannot access MeCab: %s", MeCab::getLastError());
        return {};
    }
    std::vector<MeCabQuery> mecabQueries =
        generateQueriesHelper(lattice->bos_node()->next);

    std::vector<SearchQuery> queries;
    queries.reserve(mecabQueries.size());
    std::copy(
        std::begin(mecabQueries), std::end(mecabQueries),
        std::back_inserter(queries)
    );
    return queries;
}

std::vector<MeCabQueryGenerator::MeCabQuery>
MeCabQueryGenerator::generateQueriesHelper(const MeCab::Node *node)
{
    std::vector<MeCabQuery> queries;
    while (node)
    {
        QString deconj = extractDeconjugation(node);
        QString surface = extractSurface(node);
        QString surfaceClean = extractCleanSurface(node);
        if (deconj != "*")
        {
            MeCabQuery query;
            query.deconj = deconj;
            query.surface = surface;
            query.surfaceClean = surfaceClean;
            query.source = SearchQuery::Source::mecab;
            queries.emplace_back(std::move(query));
        }

        if (node->next)
        {
            std::vector<MeCabQuery> subQueries =
                generateQueriesHelper(node->next);
            for (MeCabQuery &p : subQueries)
            {
                p.deconj.prepend(surfaceClean);
                p.surface.prepend(surface);
                p.surfaceClean.prepend(surfaceClean);
                queries.emplace_back(std::move(p));
            }
        }

        node = node->bnext;
    }
    return queries;
}

inline QString MeCabQueryGenerator::extractDeconjugation(
    const MeCab::Node *node)
{
    constexpr int WORD_INDEX{6};
    QStringList features = QString::fromUtf8(node->feature).split(',');
    if (features.size() <= WORD_INDEX)
    {
        return "";
    }
    return features[WORD_INDEX];
}

inline QString MeCabQueryGenerator::extractSurface(const MeCab::Node *node)
{
    const char *rawText = node->surface;
    rawText -= node->rlength - node->length;
    return QString::fromUtf8(rawText, node->rlength);
}

inline QString MeCabQueryGenerator::extractCleanSurface(const MeCab::Node *node)
{
    return QString::fromUtf8(node->surface, node->length);
}

/* End Query Generator */
