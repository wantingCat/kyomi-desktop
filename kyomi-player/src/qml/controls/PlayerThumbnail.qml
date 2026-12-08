import QtQuick
import QtQuick.Controls
import Ripose.Memento

Rectangle {
    id: root

    property int maxWidth: 16 * 13
    property int maxHeight: 9 * 13
    property int margin: 5
    property string path: ""
    property real position: 0

    property bool active: false
    property string loadedPath: ""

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
    color: "#E812141F"
    border.color: "#384163"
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

    Rectangle {
        anchors {
            horizontalCenter: parent.horizontalCenter
            bottom: parent.bottom
            bottomMargin: root.margin + 5
        }
        width: timeLbl.implicitWidth + 14
        height: 20
        radius: 6
        color: "#CC0B0D14"
        border.width: 1
        border.color: "#44FFFFFF"

        Label {
            id: timeLbl
            anchors.centerIn: parent
            text: Utils.toTimeString(root.position)
            color: MementoPalette.text
            font.pixelSize: 11
            font.weight: Font.DemiBold
        }
    }
}
