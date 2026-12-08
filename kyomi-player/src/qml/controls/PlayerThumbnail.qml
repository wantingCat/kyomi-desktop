import QtQuick
import Ripose.Memento

Rectangle {
    id: root

    property int maxWidth: 16 * 13
    property int maxHeight: 9 * 13
    property int margin: 15
    property string path: ""
    property real position: 0

    property bool active: false
    property string loadedPath: ""

    /**
     * Get if the given path is a remote URL.
     * @param path The path to the media.
     * @return true if the path is a remote file,
     * @return false if the path is a local file.
     */
    function isRemoteUrl(path) {
        return /^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(path)
            && !path.startsWith("file://")
    }

    function ensureLoaded() {
        if (!root.visible || !thumbnail.initialized || !root.path || root.isRemoteUrl(root.path))
        {
            return;
        }
        if (root.loadedPath !== root.path)
        {
            root.loadedPath = root.path;
            root.active = thumbnail.controller.loadFile(root.path);
        }
    }

    width: thumbnail.implicitWidth + root.margin * 2
    height: thumbnail.implicitHeight + root.margin * 2
    color: MementoPalette.window
    border.color: MementoPalette.border
    border.width: 1
    radius: 10

    Timer {
        id: seekDebounceTimer
        interval: 65
        repeat: false
        onTriggered: {
            if (root.visible && root.active)
            {
                thumbnail.controller.seekKeyframe(root.position);
            }
        }
    }

    onActiveChanged: {
        if (!root.active)
        {
            root.loadedPath = "";
            thumbnail.controller.stop();
        }
    }

    onPathChanged: {
        if (root.loadedPath !== root.path)
        {
            root.active = false;
            root.loadedPath = "";
            if (root.visible)
            {
                root.ensureLoaded();
            }
        }
    }

    onPositionChanged: {
        if (root.visible && root.active)
        {
            seekDebounceTimer.restart();
        }
    }

    onVisibleChanged: {
        if (root.visible)
        {
            root.ensureLoaded();
            if (root.active)
            {
                seekDebounceTimer.restart();
            }
        }
        else
        {
            seekDebounceTimer.stop();
        }
    }

    MpvThumbnail {
        id: thumbnail

        property bool initialized: false

        anchors.centerIn: parent
        implicitWidth: root.maxWidth
        implicitHeight: root.maxHeight

        onInitialized: {
            thumbnail.initialized = true;
            if (root.visible)
            {
                root.ensureLoaded();
            }
        }

        onFileLoaded: function(width, height) {
            const scale = Math.min(root.maxWidth / width, root.maxHeight / height, 1.0);
            thumbnail.implicitWidth = width * scale;
            thumbnail.implicitHeight = height * scale;
            if (root.visible)
            {
                thumbnail.controller.seekKeyframe(root.position);
            }
        }
    }
}
