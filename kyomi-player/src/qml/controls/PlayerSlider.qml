import QtQuick
import QtQuick.Controls
import Ripose.Memento

Slider {
    id: root

    property var chapters: []
    property bool showSkipSegments: true
    property real opStart: -1
    property real opEnd: -1
    property real edStart: -1
    property real edEnd: -1
    property bool hideHoverTimePill: false

    readonly property bool isInteractive: root.hovered || root.pressed

    readonly property real xPosition: {
        if (root.pressed)
        {
            return Math.max(0,
                Math.min(
                    root.background.width,
                    pointHandler.point.position.x
                )
            );
        }
        else if (root.hovered)
        {
            return Math.max(0, Math.min(root.background.width, hoverHandler.point.position.x));
        }
        return -1;
    }

    readonly property real cursorValue: {
        if (root.xPosition !== -1 && root.background.width > 0)
        {
            const pos = root.xPosition / root.background.width;
            return root.valueAt(pos);
        }
        return -1;
    }

    readonly property string hoveredSegmentLabel: {
        if (!root.showSkipSegments || root.cursorValue < 0)
        {
            return "";
        }
        if (root.opStart >= 0 && root.opEnd > root.opStart &&
            root.cursorValue >= root.opStart && root.cursorValue <= root.opEnd)
        {
            return "OP";
        }
        if (root.edStart >= 0 && root.edEnd > root.edStart &&
            root.cursorValue >= root.edStart && root.cursorValue <= root.edEnd)
        {
            return "ED";
        }
        return "";
    }

    implicitHeight: 24
    implicitWidth: 200
    leftPadding: 0
    topPadding: 0
    rightPadding: 0
    bottomPadding: 0
    leftInset: 0
    topInset: 0
    rightInset: 0
    bottomInset: 0

    HoverHandler {
        id: hoverHandler
        cursorShape: Qt.PointingHandCursor
        grabPermissions: PointerHandler.TakeOverForbidden
    }

    PointHandler {
        id: pointHandler
        grabPermissions: PointerHandler.TakeOverForbidden
    }

    /* Glowing circular scrubber thumb */
    handle: Item {
        x: root.leftPadding + root.visualPosition * (root.availableWidth - width)
        y: (root.height - height) / 2
        implicitWidth: 16
        implicitHeight: 16

        Rectangle {
            anchors.centerIn: parent
            width: root.isInteractive ? 24 : 16
            height: width
            radius: width / 2
            color: "#44A78BFA"
            opacity: root.isInteractive ? 1.0 : 0.0
            Behavior on width { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
            Behavior on opacity { NumberAnimation { duration: 120 } }
        }

        Rectangle {
            anchors.centerIn: parent
            width: root.isInteractive ? 14 : 10
            height: width
            radius: width / 2
            color: "#FFFFFF"
            border.width: 2
            border.color: MementoPalette.accent
            opacity: root.enabled ? (root.isInteractive ? 1.0 : 0.85) : 0.0
            Behavior on width { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        }
    }

    /* Sleek full-width cinema track */
    background: Item {
        implicitWidth: root.implicitWidth
        implicitHeight: root.implicitHeight
        width: root.availableWidth
        height: root.implicitHeight

        Rectangle {
            id: trackRail
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            height: root.isInteractive ? 7 : 4
            radius: height / 2
            color: "#38EEF0F8"
            clip: true

            Behavior on height { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }

            /* Highlighted OP segment */
            Rectangle {
                visible: root.showSkipSegments && root.to > 0 && root.opStart >= 0 && root.opEnd > root.opStart
                x: root.to > 0 ? parent.width * (root.opStart / root.to) : 0
                width: root.to > 0 ? Math.max(4, parent.width * ((root.opEnd - root.opStart) / root.to)) : 0
                height: parent.height
                color: "#CCFBBF24"
            }

            /* Highlighted ED segment */
            Rectangle {
                visible: root.showSkipSegments && root.to > 0 && root.edStart >= 0 && root.edEnd > root.edStart
                x: root.to > 0 ? parent.width * (root.edStart / root.to) : 0
                width: root.to > 0 ? Math.max(4, parent.width * ((root.edEnd - root.edStart) / root.to)) : 0
                height: parent.height
                color: "#CCFBBF24"
            }

            /* Violet progress fill */
            Rectangle {
                width: root.visualPosition * parent.width
                height: parent.height
                radius: parent.radius
                gradient: Gradient {
                    orientation: Gradient.Horizontal
                    GradientStop { position: 0.0; color: "#7C3AED" }
                    GradientStop { position: 0.7; color: "#A78BFA" }
                    GradientStop { position: 1.0; color: "#C4B5FD" }
                }
            }

            /* Subtle chapter notches */
            Repeater {
                model: root.chapters
                Rectangle {
                    visible: root.to > 0 && modelData > 0 && modelData < root.to
                    x: root.to > 0 ? parent.width * (modelData / root.to) : 0
                    y: 0
                    width: 2
                    height: parent.height
                    color: "#B80B0D14"
                }
            }
        }
    }

    /* Floating OP / ED pill label when hovering an OP or ED segment */
    Rectangle {
        visible: root.enabled && root.hoveredSegmentLabel.length > 0
        x: Math.max(4, Math.min(root.width - width - 4, root.xPosition - width / 2))
        y: root.hideHoverTimePill ? -28 : -54
        width: segLbl.implicitWidth + 14
        height: 20
        radius: 6
        color: "#E812141F"
        border.width: 1
        border.color: "#CCFBBF24"

        Label {
            id: segLbl
            anchors.centerIn: parent
            text: root.hoveredSegmentLabel
            color: "#FBBF24"
            font.pixelSize: 10
            font.bold: true
        }
    }

    /* Floating timecode pill above cursor (used when preview thumbnails are disabled or dragging) */
    Rectangle {
        visible: root.enabled && root.isInteractive && (!root.hideHoverTimePill || root.pressed) && root.cursorValue >= 0
        x: Math.max(4, Math.min(root.width - width - 4, root.xPosition - width / 2))
        y: -30
        width: hoverTimeLbl.implicitWidth + 16
        height: 22
        radius: 6
        color: "#E812141F"
        border.width: 1
        border.color: "#384163"

        Label {
            id: hoverTimeLbl
            anchors.centerIn: parent
            text: Utils.toTimeString(root.cursorValue)
            color: MementoPalette.text
            font.pixelSize: 11
            font.weight: Font.DemiBold
        }
    }
}
