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

#include <clocale>
#include <cstring>
#include <iostream>

#if defined(_WIN32)
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

#ifdef MEMENTO_QAPPLICATION
#include <QApplication>
#else
#include <QGuiApplication>
#endif // MEMENTO_QAPPLICATION

#include <QDir>
#include <QFile>
#include <QLocale>
#include <QQmlApplicationEngine>
#include <QQmlComponent>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QStyleHints>
#include <QTranslator>
#include <QUrl>

#include <mpv/client.h>

#ifdef MEMENTO_SYSTEM_QCORO
#include <QCoroQml>
#else
#include <qcoro/qml/qcoroqml.h>
#endif // MEMENTO_SYSTEM_QCORO

#include "audio/audiofiles.h"
#include "audio/audioplayer.h"
#include "definition/structuredrichtext.h"
#include "dict/dictionary.h"
#include "dict/dictionarycontroller.h"
#include "dict/dictionaryinfomodel.h"
#include "dict/dictionarysearch.h"
#include "dict/dictionarysearchcontroller.h"
#include "ipc/kyomibridge.h"
#include "manager/mainmanager.h"
#include "os/screensaver.h"
#include "player/mpvplayer.h"
#include "player/mpvthumbnail.h"
#include "quick/clipboard.h"
#include "quick/coloredimageprovider.h"
#include "quick/features.h"
#include "quick/furiganaparser.h"
#include "quick/keytracker.h"
#include "quick/paths.h"
#include "setting/migration.h"
#include "setting/settings.h"
#include "state/context.h"
#include "subtitle/subtitlelistmodel.h"
#include "subtitle/subtitlelists.h"
#include "util/utils.h"

static constexpr const char *MEMENTO_URI{"Ripose.Memento"};

/**
 * @brief Check if the --help command line arg was passed in.
 *
 * @param argc The number of command line arguments
 * @param argv The values of the command line arguments
 * @return true if the help message should be shown,
 * @return false otherwise
 */
[[nodiscard]]
static inline bool showHelpMessage(int argc, char **argv)
{
    for (int i = 1; i < argc; ++i)
    {
        if (std::strcmp(argv[i], "-h") == 0 ||
            std::strcmp(argv[i], "--help") == 0)
        {
            return true;
        }
    }
    return false;
}

[[nodiscard]]
static inline bool showVersionMessage(int argc, char **argv)
{
    for (int i = 1; i < argc; ++i)
    {
        if (std::strcmp(argv[i], "-v") == 0 ||
            std::strcmp(argv[i], "--version") == 0)
        {
            return true;
        }
    }
    return false;
}

[[nodiscard]]
static inline bool isWarmupMode(int argc, char **argv)
{
    for (int i = 1; i < argc; ++i)
    {
        if (std::strcmp(argv[i], "--warmup") == 0 ||
            std::strcmp(argv[i], "--kyomi-warmup") == 0)
        {
            return true;
        }
    }
    return false;
}

static void writeCliLine(const char *text)
{
#if defined(_WIN32)
    HANDLE hOut = GetStdHandle(STD_OUTPUT_HANDLE);
    if (hOut == nullptr || hOut == INVALID_HANDLE_VALUE)
    {
        if (AttachConsole(ATTACH_PARENT_PROCESS))
        {
            hOut = GetStdHandle(STD_OUTPUT_HANDLE);
        }
    }
    if (hOut != nullptr && hOut != INVALID_HANDLE_VALUE)
    {
        DWORD written = 0;
        WriteFile(
            hOut,
            text,
            static_cast<DWORD>(std::strlen(text)),
            &written,
            nullptr
        );
        return;
    }
#endif
    std::cout << text << std::flush;
}

/**
 * @brief Create the Memento directory structure.
 *
 * @return true if the paths exists or was created,
 * @return false if a path could not be created.
 */
[[nodiscard]]
static bool makeDirectoryStructure()
{
    QDir dir;
    return dir.mkpath(DirectoryUtils::getConfigDir()) &&
        dir.mkpath(DirectoryUtils::getDataDir()) &&
        dir.mkpath(DirectoryUtils::getCacheDir()) &&
        dir.mkpath(DirectoryUtils::getDictionaryResourceDir());
}

/**
 * @brief Register all types for use in QML.
 *
 * @param context The application context.
 */
static void registerQmlTypes(Context &context)
{
    /* QCoro Types */

    QCoro::Qml::registerTypes();

    /* Kyomi Bridge */

    qmlRegisterSingletonInstance<KyomiBridge>(
        MEMENTO_URI, 1, 0, "KyomiBridge", context.kyomiBridge()
    );

    /* Audio Types */

    qmlRegisterType<AudioFiles>(MEMENTO_URI, 1, 0, "AudioFiles");
    qmlRegisterSingletonInstance<AudioPlayer>(
        MEMENTO_URI, 1, 0, "AudioPlayer", context.audioPlayer()
    );

    /* Dictionary Types */

    qmlRegisterType<DictionaryInfo>(MEMENTO_URI, 1, 0, "DictionaryInfo");
    qmlRegisterType<Expression>(MEMENTO_URI, 1, 0, "Expression");
    qmlRegisterType<Frequency>(MEMENTO_URI, 1, 0, "Frequency");
    qmlRegisterType<Kanji>(MEMENTO_URI, 1, 0, "Kanji");
    qmlRegisterType<KanjiDefinition>(MEMENTO_URI, 1, 0, "KanjiDefinition");
    qmlRegisterType<Pitch>(MEMENTO_URI, 1, 0, "Pitch");
    qmlRegisterType<Tag>(MEMENTO_URI, 1, 0, "Tag");
    qmlRegisterType<Term>(MEMENTO_URI, 1, 0, "Term");
    qmlRegisterType<TermDefinition>(MEMENTO_URI, 1, 0, "TermDefinition");

    qmlRegisterType<Dictionary>(MEMENTO_URI, 1, 0, "Dictionary");
    qmlRegisterUncreatableType<DictionaryInfoModel>(
        MEMENTO_URI, 1, 0, "DictionaryItemModel",
        "DictionaryItemModel should only be created by DictionaryController"
    );
    qmlRegisterType<DictionarySearch>(
        MEMENTO_URI, 1, 0, "DictionarySearch"
    );
    qmlRegisterSingletonInstance<DictionaryController>(
        MEMENTO_URI, 1, 0, "DictionaryController",
        context.dictionaryController()
    );

    /* Definition Types */

    qmlRegisterSingletonInstance<StructuredRichText>(
        MEMENTO_URI, 1, 0, "StructuredRichText",
        new StructuredRichText(&context)
    );

    /* OS Types */

    qmlRegisterType<Screensaver>(MEMENTO_URI, 1, 0, "Screensaver");

    /* Player Types */

    qmlRegisterType<MpvPlayer>(MEMENTO_URI, 1, 0, "MpvPlayer");
    qmlRegisterType<MpvThumbnail>(MEMENTO_URI, 1, 0, "MpvThumbnail");
    qmlRegisterUncreatableType<MpvState>(
        MEMENTO_URI, 1, 0, "MpvState",
        "MpvState cannot be created directly from QML. "
            "Create an MpvPlayer instead."
    );
    qmlRegisterUncreatableType<MpvSubtitle>(
        MEMENTO_URI, 1, 0, "MpvSubtitle",
        "MpvSubtitle cannot be created directly from QML. "
            "Create an MpvPlayer instead."
    );
    qmlRegisterUncreatableType<MpvTrack>(
        MEMENTO_URI, 1, 0, "MpvTrack",
        "MpvSubtitle cannot be created directly from QML. "
            "Create an MpvPlayer instead."
    );
    qmlRegisterUncreatableType<MpvController>(
        MEMENTO_URI, 1, 0, "MpvController",
        "MpvController cannot be created directly from QML. "
            "Create an MpvPlayer instead."
    );

    /* Setting Types */

    qmlRegisterSingletonInstance<Settings>(
        MEMENTO_URI, 1, 0, "MementoSettings", context.settings()
    );
    qmlRegisterUncreatableType<AudioSourceModel>(
        MEMENTO_URI, 1, 0, "AudioSourceModel",
        "AudioSourceModel should only be created by MementoSettings"
    );
    qmlRegisterUncreatableType<KeybindProfile>(
        MEMENTO_URI, 1, 0, "KeybindProfile",
        "KeybindProfile should only be created by MementoSettings"
    );
    qmlRegisterUncreatableType<KeybindProfileModel>(
        MEMENTO_URI, 1, 0, "KeybindProfileModel",
        "KeybindProfileModel should only be created by MementoSettings"
    );
    qmlRegisterUncreatableMetaObject(
        Setting::staticMetaObject,
        MEMENTO_URI, 1, 0, "MementoSetting",
        "MementoSetting is an enums only namespace"
    );

    /* Quick Types */

    qmlRegisterType<Clipboard>(MEMENTO_URI, 1, 0, "Clipboard");
    qmlRegisterSingletonInstance<Features>(
        MEMENTO_URI, 1, 0, "Features", new Features(&context)
    );
    qmlRegisterSingletonInstance<FileOpenHandler>(
        MEMENTO_URI, 1, 0, "FileOpenHandler", context.fileOpenHandler()
    );
    qmlRegisterSingletonInstance<FuriganaParser>(
        MEMENTO_URI, 1, 0, "FuriganaParser",
        new FuriganaParser(context.settings(), &context)
    );
    qmlRegisterSingletonInstance<KeyTracker>(
        MEMENTO_URI, 1, 0, "KeyTracker", context.keyTracker()
    );
    qmlRegisterSingletonInstance<Paths>(
        MEMENTO_URI, 1, 0, "MementoPaths", new Paths(&context)
    );

    /* Subtitle Types */

    qmlRegisterUncreatableType<SubtitleListModel>(
        MEMENTO_URI, 1, 0, "SubtitleListModel",
        "SubtitleListModel should only be created by SubtitleLists"
    );
    qmlRegisterSingletonInstance<SubtitleLists>(
        MEMENTO_URI, 1, 0, "SubtitleLists", context.subtitleLists()
    );
}

/**
 * @brief Register all image providers with the QML application engine.
 *
 * @param engine The QML application engine.
 */
static void registerImageProviders(QQmlApplicationEngine &engine)
{
    engine.addImageProvider("colored-image", new ColoredImageProvider);
}

/**
 * @brief Get candidate translation directories for this platform/build.
 *
 * @return A list of directories that may contain Memento .qm files.
 */
[[nodiscard]]
static QStringList translationDirectories()
{
    const QString appDir = QCoreApplication::applicationDirPath();
    QStringList dirs;

#if defined(Q_OS_MACOS) && MEMENTO_BUNDLE
    dirs.emplaceBack(
        QDir(appDir).absoluteFilePath("../Resources/translations")
    );
#endif // defined(Q_OS_MACOS) && MEMENTO_BUNDLE

    dirs.emplaceBack(QDir(appDir).absoluteFilePath("translations"));

#if defined(Q_OS_UNIX) && !defined(Q_OS_MACOS)
    dirs.emplaceBack(
        QDir(appDir).absoluteFilePath("../share/memento/translations")
    );
#endif // defined(Q_OS_UNIX) && !defined(Q_OS_MACOS)

    dirs.removeDuplicates();
    return dirs;
}

/**
 * @brief Convert a QLocal::Language to a Setting::Language value.
 *
 * @param locale The locale to convert.
 * @return The corresponding language. English if it isn't supported.
 */
static Setting::Language localeToLanguage(const QLocale &locale) noexcept
{
    switch (locale.language())
    {
        case QLocale::Chinese:
            switch (locale.script())
            {
                case QLocale::TraditionalChineseScript:
                    return Setting::Language::LanguageChineseTraditional;

                case QLocale::SimplifiedChineseScript:
                    return Setting::Language::LanguageChineseSimplified;

                default:
                    break;
            }

            switch (locale.territory())
            {
                case QLocale::HongKong:
                case QLocale::Macau:
                case QLocale::Taiwan:
                    return Setting::Language::LanguageChineseTraditional;

                default:
                    return Setting::Language::LanguageChineseSimplified;
            }

        case QLocale::Korean:
            return Setting::Language::LanguageKorean;

        case QLocale::English:
        default:
            return Setting::Language::LanguageEnglish;
    }
}

/**
 * @brief Convert a setting language to the language to load.
 *
 * @param language The configured language.
 * @return The resolved language. English if the system language is unsupported.
 */
static inline Setting::Language resolveLanguage(
    Setting::Language language) noexcept
{
    if (language == Setting::Language::LanguageSystem)
    {
        return localeToLanguage(QLocale::system());
    }
    return language;
}

/**
 * @brief Install the configured application translator.
 *
 * @param translator The translator instance that will live until shutdown.
 * @param context The application context.
 */
static void installTranslator(QTranslator &translator, const Context &context)
{
    const Setting::Language language = resolveLanguage(
        context.settings()->applicationLanguage()
    );
    if (language == Setting::LanguageEnglish)
    {
        return;
    }

    QString fileName;
    switch (language)
    {
        case Setting::LanguageKorean:
            fileName = QStringLiteral("memento_ko");
            break;

        case Setting::LanguageChineseSimplified:
            fileName = QStringLiteral("memento_zh_CN");
            break;

        case Setting::LanguageChineseTraditional:
            fileName = QStringLiteral("memento_zh_TW");
            break;

        case Setting::LanguageSystem:
        case Setting::LanguageEnglish:
        default:
            return;
    }

    for (const QString &directory : translationDirectories())
    {
        if (translator.load(fileName, directory))
        {
            QCoreApplication::installTranslator(&translator);
            return;
        }
    }

    qWarning() << "Could not load translation" << fileName
               << "from" << translationDirectories();
}

/**
 * @brief Run the application.
 *
 * @return The application return code.
 */
[[nodiscard]]
static int runApplication()
{
    QQmlApplicationEngine engine;
#if defined(Q_OS_WIN)
    engine.addImportPath(QCoreApplication::applicationDirPath() + "/qml");
#endif // defined(Q_OS_WIN)
    QObject::connect(
        &engine,
        &QQmlApplicationEngine::objectCreationFailed,
        QCoreApplication::instance(),
        [] () { QCoreApplication::exit(-1); },
        Qt::QueuedConnection
    );

    Context context(&engine);
    QQmlApplicationEngine::setObjectOwnership(
        &context, QQmlEngine::CppOwnership
    );
    QCoreApplication::instance()->installEventFilter(context.fileOpenHandler());
    QCoreApplication::instance()->installEventFilter(context.keyTracker());

    QTranslator translator;
    installTranslator(translator, context);

    DictionarySearchController::createInstance(context.settings());

    registerQmlTypes(context);
    registerImageProviders(engine);

    MainManager mainManager(&engine, &context, &engine);

    engine.loadFromModule(MEMENTO_URI, "Main");

    return QCoreApplication::exec();
}

int main(int argc, char *argv[])
{
    if (showVersionMessage(argc, argv))
    {
        writeCliLine("kyomi-player 1.0.0 (Memento 2.1.0 fork)\n");
        return 0;
    }

    if (showHelpMessage(argc, argv))
    {
        writeCliLine(
            "Usage: kyomi-player [options] [url|path]\n\n"
            "Kyomi options:\n"
            "  --kyomi-rpc=<pipe|sock>     Connect to Kyomi Desktop Immersion RPC\n"
            "  --kyomi-dict-dir=<dir>      Auto-import shared Yomitan .zip archives\n"
            "  --warmup                    Prime OS/AV DLL caches and exit immediately\n"
            "  --version, -v               Print version and exit\n"
        );
        return 0;
    }

    if (isWarmupMode(argc, argv))
    {
        /* Prime static-import DLLs, libmpv init path, QPA platform plugin,
         * QML style/layout plugins, and dictionary SQLite header pages in
         * Windows' standby page cache + Defender scan cache, then exit with 0 idle RAM. */
        (void)::mpv_client_api_version();
        if (mpv_handle *warmMpv = ::mpv_create())
        {
            ::mpv_set_option_string(warmMpv, "vo", "null");
            ::mpv_set_option_string(warmMpv, "ao", "null");
            ::mpv_set_option_string(warmMpv, "config", "no");
            ::mpv_set_option_string(warmMpv, "terminal", "no");
            ::mpv_set_option_string(warmMpv, "ytdl", "no");
            ::mpv_set_option_string(warmMpv, "load-scripts", "no");
            ::mpv_initialize(warmMpv);
            ::mpv_terminate_destroy(warmMpv);
        }

        QCoreApplication::setOrganizationName("kyomi");
        QCoreApplication::setOrganizationDomain("kyomi.local");
        QCoreApplication::setApplicationName("kyomi-player");
        QGuiApplication app(argc, argv);

        /* Touch the first 8 MB of dictionaries.sqlite so OS page cache stays hot. */
        QFile dictDb(DirectoryUtils::getDictionaryDb());
        if (dictDb.open(QIODevice::ReadOnly))
        {
            constexpr qint64 MAX_WARM_BYTES = 8LL * 1024LL * 1024LL;
            qint64 readTotal = 0;
            char buf[65536];
            while (readTotal < MAX_WARM_BYTES)
            {
                const qint64 n = dictDb.read(buf, sizeof(buf));
                if (n <= 0)
                {
                    break;
                }
                readTotal += n;
            }
        }

#if defined(Q_OS_MACOS) || defined(Q_OS_WIN)
        if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
        {
            QQuickStyle::setStyle(QStringLiteral("FluentWinUI3"));
        }
#endif
        QQmlEngine engine;
#if defined(Q_OS_WIN)
        engine.addImportPath(QCoreApplication::applicationDirPath() + "/qml");
#endif
        QQmlComponent probe(&engine);
        probe.setData(
            "import QtQuick\n"
            "import QtQuick.Controls\n"
            "import QtQuick.Layouts\n"
            "import QtQuick.Window\n"
            "Item {}\n",
            QUrl(QStringLiteral("kyomi-warmup.qml"))
        );
        return 0;
    }

    /* Organization Info */
    QCoreApplication::setOrganizationName("kyomi");
    QCoreApplication::setOrganizationDomain("kyomi.local");
    QCoreApplication::setApplicationName("kyomi-player");

    /* Make the icon show up on Wayland */
    QGuiApplication::setDesktopFileName("kyomi-player");

#if defined(Q_OS_MACOS)
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Metal);
#elif defined(Q_OS_WIN)
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Direct3D11);
#else
    /* mpv uses OpenGL on these platforms, so Qt Quick must share that API. */
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
#endif

#ifdef MEMENTO_QAPPLICATION
    QApplication app(argc, argv);
#else
    QGuiApplication app(argc, argv);
#endif // MEMENTO_QAPPLICATION

    QGuiApplication::styleHints()->setColorScheme(Qt::ColorScheme::Dark);

    if (!makeDirectoryStructure())
    {
        qFatal("Could not make directory structure");
    }
    DirectoryUtils::ensureDefaultMpvConfig();

    std::setlocale(LC_NUMERIC, "C");

#if defined(Q_OS_WIN)
    app.setWindowIcon(QIcon(":/memento.ico"));
#endif // defined(Q_OS_WIN)

#if defined(Q_OS_MACOS) || defined(Q_OS_WIN)
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
    {
        QQuickStyle::setStyle(QStringLiteral("FluentWinUI3"));
    }
#else
    /* Try to avoid overriding the default theme unless it's org.kde.desktop */
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE") &&
        QQuickStyle::name() == "org.kde.desktop")
    {
        QQuickStyle::setStyle(QStringLiteral("org.kde.breeze"));
        QQuickStyle::setFallbackStyle(QStringLiteral("Fusion"));
    }
#endif // defined(Q_OS_MACOS) || defined(Q_OS_WIN)

    Migration::updateSettings();

    Dictionary::createDatabaseInstance();

    int ret = runApplication();

    DictionarySearchController::destroyInstance();
    Dictionary::destroyDatabaseInstance();

    return ret;
}
