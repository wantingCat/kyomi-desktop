import QtQuick
import QtQuick.Controls
import QtQuick.Window
import Ripose.Memento

ApplicationWindow {
    id: root

    width: 1280
    height: 720
    property bool pinnedOnTop: false
    flags: pinnedOnTop ? (Qt.Window | Qt.WindowStaysOnTopHint) : Qt.Window
    visible: !KyomiBridge.standby || KyomiBridge.windowVisible
    color: MementoPalette.base
    title: {
        if (KyomiBridge.showTitle.length > 0 && KyomiBridge.epKey.length > 0)
        {
            return `${KyomiBridge.showTitle} · Ep ${KyomiBridge.epKey} — Kyomi Player · 興味`;
        }
        if (player.state.title)
        {
            return `${player.state.title} — Kyomi Player · 興味`;
        }
        return "Kyomi Player · 興味";
    }

    palette.window: MementoPalette.window
    palette.windowText: MementoPalette.windowText
    palette.base: MementoPalette.base
    palette.alternateBase: MementoPalette.alternateBase
    palette.text: MementoPalette.text
    palette.button: MementoPalette.button
    palette.buttonText: MementoPalette.buttonText
    palette.highlight: MementoPalette.highlight
    palette.highlightedText: MementoPalette.highlightedText
    palette.placeholderText: MementoPalette.placeholderText
    palette.mid: MementoPalette.mid
    palette.dark: MementoPalette.dark
    palette.light: MementoPalette.light

    /* Return focus to the player after closing a popup or dialog */
    onActiveFocusItemChanged: {
        let item = contentItem;
        while (item)
        {
            if (activeFocusItem === item)
            {
                player.forceActiveFocus();
                return;
            }
            item = item.parent;
        }
    }

    function updateWindowSize(requestedWidth, requestedHeight) {
        if (root.visibility !== Window.Windowed ||
            fullscreenController.restoringMaximized)
        {
            return;
        }

        if (toolSplitView.visible)
        {
            requestedWidth += toolSplitView.width;
        }

        const scaleFactor = MementoSettings.behaviorAutoFitPercent / 100.0;
        requestedWidth *= scaleFactor;
        requestedHeight *= scaleFactor;

        const maxWidth = Screen.width;
        const maxHeight = Screen.height;

        const scale = Math.min(maxWidth / requestedWidth, maxHeight / requestedHeight, 1.0);
        const finalWidth = requestedWidth * scale;
        const finalHeight = requestedHeight * scale;

        root.width = finalWidth;
        root.height = finalHeight;

        root.x = Screen.virtualX + (maxWidth - finalWidth) / 2;
        root.y = Screen.virtualY + (maxHeight - finalHeight) / 2;
    }

    Loader {
        active: Features.isMacos
        sourceComponent: Component {
            Connections {
                target: root
                function onVisibilityChanged() {
                    switch (root.visibility)
                    {
                    case Window.Windowed:
                    case Window.Maximized:
                        player.controller.setFullscreen(false);
                        break;
                    case Window.FullScreen:
                        player.controller.setFullscreen(true);
                        break;
                    }
                }
            }
        }
    }

    Connections {
        target: KyomiBridge
        function onActivateWindowRequested() {
            if (!player.fileReady)
            {
                player.loadingMedia = true;
            }
            root.visible = true;
            root.showNormal();
            root.raise();
            root.requestActivate();
        }
    }

    FullscreenController {
        id: fullscreenController
        window: root
        fullscreen: player.state.fullscreen
    }

    SplitView {
        id: mainSplitView
        anchors.fill: parent

        handle: Rectangle {
            id: handleDelegate
            implicitWidth: 1
            color: {
                if (SplitHandle.pressed)
                {
                    return MementoPalette.accent;
                }
                else if (SplitHandle.hovered)
                {
                    return MementoPalette.light;
                }
                return MementoPalette.border;
            }

            containmentMask: Item {
                x: (handleDelegate.width - width) / 2
                width: 10
                height: handleDelegate.height
            }

            MouseArea {
                x: handleDelegate.containmentMask.x
                width: handleDelegate.containmentMask.width
                height: handleDelegate.height
                cursorShape: Qt.SplitHCursor
                acceptedButtons: Qt.NoButton
                propagateComposedEvents: true
            }
        }

        Player {
            id: player

            SplitView.fillWidth: true
            SplitView.fillHeight: true
            SplitView.minimumWidth: 400

            objectName: "mainPlayer"
            focusPolicy: Qt.WheelFocus
            focus: true
            pinnedOnTop: root.pinnedOnTop
            onTogglePinRequested: root.pinnedOnTop = !root.pinnedOnTop

            property bool renderReady: false
            property bool fileReady: false
            property var pendingFiles: []
            property bool loadingMedia: hasCliMediaArgs()

            loadingOverlayVisible: root.visible && loadingMedia

            function hasCliMediaArgs() {
                const args = Qt.application.arguments;
                for (let i = 1; i < args.length; ++i)
                {
                    const a = args[i];
                    if (a && a.length > 0 && !a.startsWith("--"))
                    {
                        return true;
                    }
                }
                return false;
            }

            onInitialized: {
                renderReady = true;
                const queued = pendingFiles;
                pendingFiles = [];
                const files = FileOpenHandler.takePendingFiles();
                if (queued.length > 0)
                {
                    loadingMedia = true;
                    player.controller.loadFile(queued);
                }
                else if (files.length > 0)
                {
                    loadingMedia = true;
                    player.controller.loadFile(files);
                }
                else if (hasCliMediaArgs())
                {
                    loadingMedia = true;
                    player.controller.loadArgs(Qt.application.arguments);
                }
                else
                {
                    player.controller.loadArgs(Qt.application.arguments);
                    loadingMedia = false;
                }
            }
            onShutdown: Qt.quit()
            onFileLoadingStarted: {
                fileReady = false;
                loadingMedia = true;
            }
            onFileLoadEnded: {
                if (!fileReady)
                {
                    loadingMedia = false;
                }
            }
            onFileLoaded: function(w, h) {
                fileReady = true;
                loadingMedia = false;
                if (!root.visible)
                {
                    root.visible = true;
                    root.showNormal();
                    root.raise();
                    root.requestActivate();
                }
                if (MementoSettings.behaviorAutoFit && w > 0 && h > 0)
                {
                    root.updateWindowSize(w, h);
                }

                if (player.state.path.length > 0)
                {
                    MementoSettings.recentFilesAdd(player.state.path);
                }

                player.controller.play();
            }
            onAuxiliarySearchRequested: function(text) {
                MementoSettings.windowSearch = true;
                searchPageLoader.loaded = true;
                if (searchPageLoader.item)
                {
                    searchPageLoader.item.setQuery(text);
                }
            }

            Connections {
                target: FileOpenHandler
                function onFilesOpened(files) {
                    if (player.renderReady)
                    {
                        player.controller.loadFile(files);
                    }
                    else
                    {
                        player.pendingFiles = files;
                    }
                }
            }

            DropArea {
                anchors.fill: parent
                onDropped: function(event) {
                    if (player.renderReady)
                    {
                        player.controller.loadFile(event.text);
                    }
                    else
                    {
                        player.pendingFiles = [event.text];
                    }
                }
            }
        }

        SplitView {
            id: toolSplitView

            readonly property bool hasVisibleChildren:
                MementoSettings.windowSearch || MementoSettings.windowSubtitleList

            property real savedWidth: 340
            onWidthChanged: {
                if (width > 0 && width !== SplitView.minimumWidth)
                {
                    toolSplitView.savedWidth = width;
                }
            }

            SplitView.preferredWidth: toolSplitView.hasVisibleChildren ? toolSplitView.savedWidth : 0
            SplitView.minimumWidth: toolSplitView.hasVisibleChildren ? 280 : 0
            parent: toolSplitView.hasVisibleChildren ? mainSplitView : null
            visible: toolSplitView.hasVisibleChildren
            orientation: Qt.Vertical

            Item {
                id: inlineSearchHost
                SplitView.minimumHeight: 200
                SplitView.preferredHeight: 380
                visible: MementoSettings.windowSearch
            }

            Item {
                id: inlineSubtitleListHost
                SplitView.minimumHeight: 200
                visible: MementoSettings.windowSubtitleList
            }
        }
    }

    Loader {
        id: searchPageLoader
        property bool loaded: false
        active: loaded || MementoSettings.windowSearch
        source: Qt.resolvedUrl("controls/ManualSearchPage.qml")
        parent: inlineSearchHost
        anchors.fill: parent
        visible: MementoSettings.windowSearch
        onLoaded: loaded = true
    }

    Loader {
        id: subtitleListPageLoader
        property bool loaded: false
        active: loaded || MementoSettings.windowSubtitleList
        source: Qt.resolvedUrl("controls/SubtitleListPage.qml")
        parent: inlineSubtitleListHost
        anchors.fill: parent
        visible: MementoSettings.windowSubtitleList
        onLoaded: {
            loaded = true;
            if (item)
            {
                item.player = player;
            }
        }
    }
}
