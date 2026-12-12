import QtQuick

/**
 * Hand-crafted Kyomi Primary Logo animated across its 14-state Figma "Dublicate" cycle:
 * Act 1: Closed hollow 「」 square unfolds wide while the gradient play triangle blooms.
 * Act 2: Play triangle performs a crisp 360° clockwise spin (▶ → ▼ → ◀ → ▲ → ▶).
 * Act 3: Brackets and play triangle contract smoothly back into the closed square.
 */
Item {
    id: root

    property real size: 96
    property bool animating: true

    readonly property real s: size / 216.0
    property real closeAngle: 0.0
    property real playScale: 1.0
    property real playAngle: 0.0

    implicitWidth: size
    implicitHeight: size
    width: size
    height: size

    onAnimatingChanged: {
        if (!animating)
        {
            openBracket.x = 0;
            openBracket.y = 0;
            closeBracket.x = 0;
            closeBracket.y = 0;
            root.closeAngle = 0.0;
            root.playScale = 1.0;
            root.playAngle = 0.0;
            playTriangle.opacity = 1.0;
        }
    }

    Image {
        anchors.fill: parent
        source: "qrc:/images/kyomi-logo-bg.svg"
        sourceSize: Qt.size(Math.round(root.size * 2), Math.round(root.size * 2))
        smooth: true
        mipmap: true
    }

    Image {
        id: playTriangle
        anchors.fill: parent
        source: "qrc:/images/kyomi-logo-play.svg"
        sourceSize: Qt.size(Math.round(root.size * 2), Math.round(root.size * 2))
        smooth: true
        mipmap: true
        opacity: root.animating ? 0.0 : 1.0

        /* Scale and rotate around the exact geometric centroid (106.53, 108.35) of the triangle */
        transform: [
            Scale {
                origin.x: 106.53 * root.s
                origin.y: 108.35 * root.s
                xScale: root.playScale
                yScale: root.playScale
            },
            Rotation {
                origin.x: 106.53 * root.s
                origin.y: 108.35 * root.s
                angle: root.playAngle
            }
        ]
    }

    Image {
        id: openBracket
        width: root.width
        height: root.height
        x: root.animating ? 35.16 * root.s : 0
        y: root.animating ? 45.0 * root.s : 0
        source: "qrc:/images/kyomi-logo-open.svg"
        sourceSize: Qt.size(Math.round(root.size * 2), Math.round(root.size * 2))
        smooth: true
        mipmap: true
    }

    Image {
        id: closeBracket
        width: root.width
        height: root.height
        x: root.animating ? -41.57 * root.s : 0
        y: root.animating ? -47.23 * root.s : 0
        source: "qrc:/images/kyomi-logo-close.svg"
        sourceSize: Qt.size(Math.round(root.size * 2), Math.round(root.size * 2))
        smooth: true
        mipmap: true

        transform: Rotation {
            origin.x: 173.4 * root.s
            origin.y: 178.0 * root.s
            angle: root.closeAngle
        }
    }

    SequentialAnimation {
        id: loopAnim
        running: root.animating && root.visible
        loops: Animation.Infinite

        /* State 1: Closed hollow square */
        ScriptAction {
            script: {
                openBracket.x = 35.16 * root.s;
                openBracket.y = 45.0 * root.s;
                closeBracket.x = -41.57 * root.s;
                closeBracket.y = -47.23 * root.s;
                root.closeAngle = 2.35;
                root.playScale = 0.06;
                root.playAngle = 0.0;
                playTriangle.opacity = 0.0;
            }
        }
        PauseAnimation { duration: 150 }

        /* Act 1 (States 2–7): Brackets unfold wide & gradient play triangle blooms */
        ParallelAnimation {
            NumberAnimation { target: openBracket; property: "x"; to: 11.2 * root.s; duration: 210; easing.type: Easing.OutQuad }
            NumberAnimation { target: openBracket; property: "y"; to: 21.0 * root.s; duration: 210; easing.type: Easing.OutQuad }
            NumberAnimation { target: closeBracket; property: "x"; to: -14.3 * root.s; duration: 210; easing.type: Easing.OutQuad }
            NumberAnimation { target: closeBracket; property: "y"; to: -19.0 * root.s; duration: 210; easing.type: Easing.OutQuad }
            NumberAnimation { target: root; property: "playScale"; to: 0.56; duration: 210; easing.type: Easing.OutQuad }
            NumberAnimation { target: playTriangle; property: "opacity"; to: 1.0; duration: 150; easing.type: Easing.OutQuad }
        }

        ParallelAnimation {
            NumberAnimation { target: openBracket; property: "x"; to: -21.5 * root.s; duration: 340; easing.type: Easing.OutCubic }
            NumberAnimation { target: openBracket; property: "y"; to: -13.0 * root.s; duration: 340; easing.type: Easing.OutCubic }
            NumberAnimation { target: closeBracket; property: "x"; to: 18.1 * root.s; duration: 340; easing.type: Easing.OutCubic }
            NumberAnimation { target: closeBracket; property: "y"; to: 13.5 * root.s; duration: 340; easing.type: Easing.OutCubic }
            NumberAnimation { target: root; property: "playScale"; to: 1.26; duration: 340; easing.type: Easing.OutCubic }
        }

        /* Act 2 (States 8–12): Brackets hold wide while play triangle spins 360° clockwise */
        NumberAnimation {
            target: root
            property: "playAngle"
            from: 0.0
            to: 360.0
            duration: 760
            easing.type: Easing.InOutCubic
        }

        /* Act 3 (States 13–14): Contract smoothly back into the closed hollow square */
        ParallelAnimation {
            NumberAnimation { target: openBracket; property: "x"; to: -8.8 * root.s; duration: 240; easing.type: Easing.InOutQuad }
            NumberAnimation { target: openBracket; property: "y"; to: 1.0 * root.s; duration: 240; easing.type: Easing.InOutQuad }
            NumberAnimation { target: closeBracket; property: "x"; to: 5.7 * root.s; duration: 240; easing.type: Easing.InOutQuad }
            NumberAnimation { target: closeBracket; property: "y"; to: 1.0 * root.s; duration: 240; easing.type: Easing.InOutQuad }
            NumberAnimation { target: root; property: "playScale"; to: 0.84; duration: 240; easing.type: Easing.InOutQuad }
        }

        ParallelAnimation {
            NumberAnimation { target: openBracket; property: "x"; to: 35.16 * root.s; duration: 260; easing.type: Easing.InCubic }
            NumberAnimation { target: openBracket; property: "y"; to: 45.0 * root.s; duration: 260; easing.type: Easing.InCubic }
            NumberAnimation { target: closeBracket; property: "x"; to: -41.57 * root.s; duration: 260; easing.type: Easing.InCubic }
            NumberAnimation { target: closeBracket; property: "y"; to: -47.23 * root.s; duration: 260; easing.type: Easing.InCubic }
            NumberAnimation { target: root; property: "playScale"; to: 0.06; duration: 220; easing.type: Easing.InCubic }
            NumberAnimation { target: playTriangle; property: "opacity"; to: 0.0; duration: 190; easing.type: Easing.InCubic }
        }

        PauseAnimation { duration: 120 }
    }
}
