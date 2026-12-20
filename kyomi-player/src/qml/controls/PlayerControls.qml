import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Ripose.Memento

Item {
    id: root

    required property Player player

    readonly property real position: durationSlider.position
    readonly property bool menuOpen:
        audioMenu.visible ||
        subMenu.visible ||
        speedMenu.visible ||
        quickTweaksPopup.visible

    property int lastNonZeroVolume: 100

    height: 112

    function makeTrackName(track) {
        let name = qsTr("Track %1").arg(track.id);
        if (track.language)
        {
            name += ` [${track.language}]`;
        }
        if (track.title)
        {
            name += ` — ${track.title}`;
        }
        return name;
    }

    function formatSpeed(sp) {
        if (!sp || sp <= 0)
        {
            return "1.0x";
        }
        const rounded = Math.round(sp * 100) / 100;
        if (Math.abs(rounded - Math.round(rounded)) < 0.001)
        {
            return `${rounded.toFixed(1)}x`;
        }
        return `${rounded}x`;
    }

    function formatDelay(sec) {
        const val = Math.round((sec || 0) * 10) / 10;
        const sign = val > 0 ? "+" : "";
        return `${sign}${val.toFixed(1)}s`;
    }

    /* Smooth edge-to-edge cinema dark gradient (zero box border) */
    Rectangle {
        anchors.fill: parent
        gradient: Gradient {
            GradientStop { position: 0.0; color: "#00070910" }
            GradientStop { position: 0.38; color: "#88070910" }
            GradientStop { position: 0.72; color: "#D6070910" }
            GradientStop { position: 1.0; color: "#F2070910" }
        }
    }

    /* Prevent clicks on lower controls strip from toggling video pause */
    MouseArea {
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        height: 82
        acceptedButtons: Qt.AllButtons
    }

    ColumnLayout {
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
            leftMargin: 22
            rightMargin: 22
            bottomMargin: 12
        }
        spacing: 8

        /* Full-width Cinema seekbar */
        PlayerSlider {
            id: durationSlider
            Layout.fillWidth: true
            focusPolicy: Qt.NoFocus
            enabled: from !== to
            from: 0
            to: root.player.state.duration
            chapters: root.player.state.chapters
            showSkipSegments: KyomiBridge.skipOpedButton
            opStart: KyomiBridge.opStart
            opEnd: KyomiBridge.opEnd
            edStart: KyomiBridge.edStart
            edEnd: KyomiBridge.edEnd
            hideHoverTimePill: MementoSettings.behaviorOscPreviewThumbnails &&
                               thumbnailLoader.item !== null &&
                               thumbnailLoader.item.active
            onHoveredChanged: {
                if (hovered && MementoSettings.behaviorOscPreviewThumbnails)
                {
                    thumbnailLoader.requested = true;
                }
            }
            onMoved: root.player.controller.seek(value)

            Timer {
                id: durationUpdateTimer
                interval: 250
                running: true
                repeat: true
                onTriggered: {
                    if (!durationSlider.pressed)
                    {
                        durationSlider.value = root.player.state.timePosition;
                    }
                }
            }
        }

        /* Transport & Immersion Controls Row */
        RowLayout {
            id: controlRow
            Layout.fillWidth: true
            spacing: 6

            /* Play / Pause */
            Rectangle {
                implicitWidth: 36
                implicitHeight: 36
                radius: 18
                color: playBtnHover.hovered ? "#28FFFFFF" : "transparent"

                Image {
                    anchors.centerIn: parent
                    width: 20
                    height: 20
                    sourceSize.width: 20
                    sourceSize.height: 20
                    source: Utils.toImageProvider(
                        root.player.state.pause ? "play" : "pause",
                        MementoPalette.highlightedText
                    )
                }

                HoverHandler {
                    id: playBtnHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.player.state.pause
                        ? root.player.controller.play()
                        : root.player.controller.pause()
                }
            }

            /* Previous Subtitle */
            Rectangle {
                implicitWidth: 32
                implicitHeight: 32
                radius: 16
                color: prevSubHover.hovered ? "#22FFFFFF" : "transparent"

                Image {
                    anchors.centerIn: parent
                    width: 18
                    height: 18
                    source: Utils.toImageProvider("skip-previous", MementoPalette.text)
                }

                ToolTip.visible: prevSubHover.hovered
                ToolTip.text: qsTr("Previous subtitle")

                HoverHandler {
                    id: prevSubHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.player.controller.subtitleSeek(-1, true)
                }
            }

            /* Next Subtitle */
            Rectangle {
                implicitWidth: 32
                implicitHeight: 32
                radius: 16
                color: nextSubHover.hovered ? "#22FFFFFF" : "transparent"

                Image {
                    anchors.centerIn: parent
                    width: 18
                    height: 18
                    source: Utils.toImageProvider("skip-next", MementoPalette.text)
                }

                ToolTip.visible: nextSubHover.hovered
                ToolTip.text: qsTr("Next subtitle")

                HoverHandler {
                    id: nextSubHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.player.controller.subtitleSeek(1, true)
                }
            }

            /* Volume Mute Toggle + Slim Inline Slider */
            Item {
                implicitHeight: 32
                implicitWidth: volRow.implicitWidth

                RowLayout {
                    id: volRow
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 4

                    Rectangle {
                        implicitWidth: 32
                        implicitHeight: 32
                        radius: 16
                        color: muteHover.hovered ? "#22FFFFFF" : "transparent"

                        Image {
                            anchors.centerIn: parent
                            width: 18
                            height: 18
                            source: Utils.toImageProvider(
                                root.player.state.volume <= 0 ? "volume-off" : "volume-on",
                                MementoPalette.text
                            )
                        }

                        HoverHandler {
                            id: muteHover
                            cursorShape: Qt.PointingHandCursor
                        }

                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                if (root.player.state.volume > 0)
                                {
                                    root.lastNonZeroVolume = root.player.state.volume;
                                    root.player.controller.setVolume(0);
                                }
                                else
                                {
                                    root.player.controller.setVolume(Math.max(root.lastNonZeroVolume, 50));
                                }
                            }
                        }
                    }

                    Slider {
                        id: volumeSlider
                        Layout.preferredWidth: 74
                        implicitHeight: 20
                        focusPolicy: Qt.NoFocus
                        from: 0
                        to: Math.max(100, root.player.state.maxVolume)
                        value: root.player.state.volume
                        onMoved: root.player.controller.setVolume(Math.round(value))

                        background: Rectangle {
                            x: volumeSlider.leftPadding
                            y: volumeSlider.topPadding + volumeSlider.availableHeight / 2 - height / 2
                            width: volumeSlider.availableWidth
                            height: 4
                            radius: 2
                            color: "#38EEF0F8"

                            Rectangle {
                                width: volumeSlider.visualPosition * parent.width
                                height: parent.height
                                radius: 2
                                color: MementoPalette.accent
                            }
                        }

                        handle: Rectangle {
                            x: volumeSlider.leftPadding + volumeSlider.visualPosition * (volumeSlider.availableWidth - width)
                            y: volumeSlider.topPadding + volumeSlider.availableHeight / 2 - height / 2
                            width: 12
                            height: 12
                            radius: 6
                            color: "#FFFFFF"
                            border.width: 2
                            border.color: MementoPalette.accent
                        }
                    }
                }
            }

            /* Timecode */
            Row {
                Layout.leftMargin: 6
                spacing: 4

                Label {
                    text: Utils.toTimeString(durationSlider.value)
                    color: MementoPalette.text
                    font.pixelSize: 13
                    font.weight: Font.Medium
                }

                Label {
                    text: "/"
                    color: MementoPalette.placeholderText
                    font.pixelSize: 13
                }

                Label {
                    text: Utils.toTimeString(root.player.state.duration)
                    color: MementoPalette.placeholderText
                    font.pixelSize: 13
                }
            }

            Item { Layout.fillWidth: true }

            /* Glowing 振 Furigana Pill Toggle */
            Rectangle {
                visible: Features.mecab
                implicitHeight: 32
                implicitWidth: furiRow.implicitWidth + 18
                radius: 16
                color: MementoSettings.searchSubtitleFurigana
                    ? "#CC2E234D"
                    : (furiHover.hovered ? "#2AFFFFFF" : "#6612141F")
                border.width: 1
                border.color: MementoSettings.searchSubtitleFurigana
                    ? MementoPalette.accent
                    : "#38EEF0F8"

                Row {
                    id: furiRow
                    anchors.centerIn: parent
                    spacing: 6

                    Rectangle {
                        width: 20
                        height: 20
                        radius: 10
                        anchors.verticalCenter: parent.verticalCenter
                        color: MementoSettings.searchSubtitleFurigana
                            ? MementoPalette.accent
                            : "#30FFFFFF"

                        Label {
                            anchors.centerIn: parent
                            text: "振"
                            font.pixelSize: 11
                            font.bold: true
                            color: MementoSettings.searchSubtitleFurigana ? "#0B0D14" : "#EEF0F8"
                        }
                    }

                    Label {
                        anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Furigana")
                        font.pixelSize: 12
                        font.weight: MementoSettings.searchSubtitleFurigana ? Font.DemiBold : Font.Medium
                        color: MementoSettings.searchSubtitleFurigana ? "#FFFFFF" : MementoPalette.text
                    }
                }

                ToolTip.visible: furiHover.hovered
                ToolTip.text: qsTr("Toggle Furigana (R)")

                HoverHandler {
                    id: furiHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        const next = !MementoSettings.searchSubtitleFurigana;
                        MementoSettings.searchSubtitleFurigana = next;
                        KyomiBridge.updatePlayerSetting("player_furigana", next ? "1" : "0");
                    }
                }
            }

            /* Auto-Pause per subtitle toggle */
            Rectangle {
                implicitWidth: 32
                implicitHeight: 32
                radius: 16
                color: MementoSettings.behaviorSubtitlePause
                    ? "#CC3B2E68"
                    : (autoPauseHover.hovered ? "#22FFFFFF" : "transparent")
                border.width: MementoSettings.behaviorSubtitlePause ? 1 : 0
                border.color: MementoPalette.accent

                Image {
                    anchors.centerIn: parent
                    width: 16
                    height: 16
                    sourceSize.width: 16
                    sourceSize.height: 16
                    source: Utils.toImageProvider(
                        "pause",
                        MementoSettings.behaviorSubtitlePause
                            ? MementoPalette.highlightedText
                            : MementoPalette.text
                    )
                }

                ToolTip.visible: autoPauseHover.hovered
                ToolTip.text: MementoSettings.behaviorSubtitlePause
                    ? qsTr("Auto-Pause at subtitle end: ON (A)")
                    : qsTr("Auto-Pause at subtitle end: OFF (A)")

                HoverHandler {
                    id: autoPauseHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        const next = !MementoSettings.behaviorSubtitlePause;
                        MementoSettings.behaviorSubtitlePause = next;
                        KyomiBridge.updatePlayerSetting("player_sub_auto_pause", next ? "1" : "0");
                    }
                }
            }

            /* Audio Track Selector */
            Rectangle {
                id: audioTrackBtn
                implicitHeight: 30
                implicitWidth: audioLbl.implicitWidth + 16
                radius: 8
                color: audioMenu.visible
                    ? "#CC3B2E68"
                    : (audioHover.hovered ? "#26FFFFFF" : "#5512141F")
                border.width: 1
                border.color: audioMenu.visible ? MementoPalette.accent : "#33EEF0F8"

                Label {
                    id: audioLbl
                    anchors.centerIn: parent
                    text: {
                        const tracks = root.player.state.audioTracks;
                        for (let i = 0; i < tracks.length; ++i)
                        {
                            if (tracks[i].id === root.player.state.aid && tracks[i].language)
                            {
                                return tracks[i].language.toUpperCase().substring(0, 3);
                            }
                        }
                        return "AUD";
                    }
                    color: MementoPalette.text
                    font.pixelSize: 11
                    font.bold: true
                }

                ToolTip.visible: audioHover.hovered
                ToolTip.text: qsTr("Audio Track")

                HoverHandler {
                    id: audioHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: audioMenu.popup(audioTrackBtn, 0, -audioMenu.implicitHeight - 8)
                }

                Menu {
                    id: audioMenu
                    title: qsTr("Audio Track")

                    MenuItem {
                        text: qsTr("Mute / None")
                        checkable: true
                        checked: root.player.state.aid === 0
                        onTriggered: root.player.controller.setAid(0)
                    }

                    Instantiator {
                        model: root.player.state.audioTracks
                        delegate: MenuItem {
                            text: root.makeTrackName(modelData)
                            checkable: true
                            checked: root.player.state.aid === modelData.id
                            onTriggered: root.player.controller.setAid(modelData.id)
                        }
                        onObjectAdded: (index, object) => audioMenu.insertItem(index + 1, object)
                        onObjectRemoved: (index, object) => audioMenu.removeItem(object)
                    }
                }
            }

            /* CC / Subtitle Track Selector */
            Rectangle {
                id: subTrackBtn
                implicitHeight: 30
                implicitWidth: ccLbl.implicitWidth + 16
                radius: 8
                color: subMenu.visible
                    ? "#CC3B2E68"
                    : (root.player.showSubtitles
                        ? (subHover.hovered ? "#EEFFFFFF" : "#D8EEF0F8")
                        : (subHover.hovered ? "#26FFFFFF" : "#5512141F"))
                border.width: 1
                border.color: subMenu.visible
                    ? MementoPalette.accent
                    : (root.player.showSubtitles ? "#FFFFFF" : "#33EEF0F8")

                Label {
                    id: ccLbl
                    anchors.centerIn: parent
                    text: "CC"
                    color: (root.player.showSubtitles && !subMenu.visible) ? "#0B0D14" : MementoPalette.text
                    font.pixelSize: 11
                    font.bold: true
                }

                ToolTip.visible: subHover.hovered
                ToolTip.text: qsTr("Subtitle Tracks")

                HoverHandler {
                    id: subHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: subMenu.popup(subTrackBtn, 0, -subMenu.implicitHeight - 8)
                }

                Menu {
                    id: subMenu
                    title: qsTr("Subtitles")

                    MenuItem {
                        text: qsTr("Show Subtitles (S)")
                        checkable: true
                        checked: root.player.showSubtitles
                        onTriggered: root.player.showSubtitles = checked
                    }

                    MenuItem {
                        text: qsTr("Load External Subtitle…")
                        onTriggered: root.player.openSubtitleDialog()
                    }

                    MenuSeparator {}

                    MenuItem {
                        text: qsTr("Off / None")
                        checkable: true
                        checked: root.player.state.sid === 0
                        onTriggered: root.player.controller.setSid(0)
                    }

                    Instantiator {
                        model: root.player.state.subtitleTracks
                        delegate: MenuItem {
                            text: root.makeTrackName(modelData)
                            checkable: true
                            checked: root.player.state.sid === modelData.id
                            onTriggered: root.player.controller.setSid(modelData.id)
                        }
                        onObjectAdded: (index, object) => subMenu.insertItem(3 + index + 1, object)
                        onObjectRemoved: (index, object) => subMenu.removeItem(object)
                    }
                }
            }

            /* Speed Selector */
            Rectangle {
                id: speedBtn
                implicitHeight: 30
                implicitWidth: speedLbl.implicitWidth + 14
                radius: 8
                color: speedMenu.visible
                    ? "#CC3B2E68"
                    : (speedHover.hovered ? "#26FFFFFF" : "transparent")
                border.width: speedMenu.visible ? 1 : 0
                border.color: MementoPalette.accent

                Label {
                    id: speedLbl
                    anchors.centerIn: parent
                    text: root.formatSpeed(root.player.state.speed)
                    color: Math.abs(root.player.state.speed - 1.0) > 0.01
                        ? MementoPalette.accent
                        : MementoPalette.text
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                }

                ToolTip.visible: speedHover.hovered
                ToolTip.text: qsTr("Playback Speed")

                HoverHandler {
                    id: speedHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: speedMenu.popup(speedBtn, 0, -speedMenu.implicitHeight - 8)
                }

                Menu {
                    id: speedMenu
                    title: qsTr("Playback Speed")

                    Repeater {
                        model: [0.75, 0.85, 0.9, 1.0, 1.15, 1.25, 1.5, 2.0]
                        delegate: MenuItem {
                            required property real modelData
                            text: `${modelData.toFixed(modelData === 0.9 || modelData === 1.0 || modelData === 1.5 || modelData === 2.0 ? 1 : 2)}x`
                            checkable: true
                            checked: Math.abs(root.player.state.speed - modelData) < 0.02
                            onTriggered: root.player.controller.setSpeed(modelData)
                        }
                    }
                }
            }

            /* Quick Tweaks Button + Glass Popover */
            Rectangle {
                id: quickTweaksBtn
                implicitWidth: 34
                implicitHeight: 32
                radius: 8
                color: quickTweaksPopup.visible
                    ? MementoPalette.accent
                    : (tweaksHover.hovered ? "#26FFFFFF" : "transparent")

                Image {
                    anchors.centerIn: parent
                    width: 18
                    height: 18
                    sourceSize.width: 18
                    sourceSize.height: 18
                    source: Utils.toImageProvider(
                        "gear",
                        quickTweaksPopup.visible
                            ? MementoPalette.base
                            : MementoPalette.text
                    )
                }

                ToolTip.visible: tweaksHover.hovered && !quickTweaksPopup.visible
                ToolTip.text: qsTr("Quick Tweaks & Settings")

                HoverHandler {
                    id: tweaksHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: quickTweaksPopup.visible ? quickTweaksPopup.close() : quickTweaksPopup.open()
                }

                Popup {
                    id: quickTweaksPopup
                    x: -width + quickTweaksBtn.width + 6
                    y: -height - 14
                    width: 268
                    padding: 14
                    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent

                    background: Rectangle {
                        color: "#F012141F"
                        border.color: "#384163"
                        border.width: 1
                        radius: 14
                    }

                    contentItem: ColumnLayout {
                        spacing: 12

                        /* Subtitle Size */
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4

                            RowLayout {
                                Layout.fillWidth: true
                                Label {
                                    text: qsTr("Subtitle Size")
                                    color: MementoPalette.text
                                    font.pixelSize: 12
                                    font.weight: Font.DemiBold
                                }
                                Item { Layout.fillWidth: true }
                                Label {
                                    text: `${Math.round(MementoSettings.interfaceSubtitleScale * 1000)}%`
                                    color: MementoPalette.accent
                                    font.pixelSize: 11
                                    font.bold: true
                                }
                            }

                            Slider {
                                id: qtSubScale
                                Layout.fillWidth: true
                                implicitHeight: 20
                                from: 0.025
                                to: 0.10
                                stepSize: 0.005
                                value: MementoSettings.interfaceSubtitleScale
                                onMoved: {
                                    const v = Math.round(value * 1000) / 1000;
                                    MementoSettings.interfaceSubtitleScale = v;
                                    KyomiBridge.updatePlayerSetting("player_sub_scale", String(v));
                                }

                                background: Rectangle {
                                    x: qtSubScale.leftPadding
                                    y: qtSubScale.topPadding + qtSubScale.availableHeight / 2 - height / 2
                                    width: qtSubScale.availableWidth
                                    height: 4
                                    radius: 2
                                    color: "#323752"
                                    Rectangle {
                                        width: qtSubScale.visualPosition * parent.width
                                        height: parent.height
                                        radius: 2
                                        color: MementoPalette.accent
                                    }
                                }

                                handle: Rectangle {
                                    x: qtSubScale.leftPadding + qtSubScale.visualPosition * (qtSubScale.availableWidth - width)
                                    y: qtSubScale.topPadding + qtSubScale.availableHeight / 2 - height / 2
                                    width: 14
                                    height: 14
                                    radius: 7
                                    color: "#FFFFFF"
                                    border.width: 2
                                    border.color: MementoPalette.accent
                                }
                            }
                        }

                        /* Sub Timing ±0.1s */
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 6

                            RowLayout {
                                Layout.fillWidth: true
                                Label {
                                    text: qsTr("Sub Timing")
                                    color: MementoPalette.text
                                    font.pixelSize: 12
                                    font.weight: Font.DemiBold
                                }
                                Item { Layout.fillWidth: true }
                                Label {
                                    text: root.formatDelay(root.player.state.subtitle.delay)
                                    color: Math.abs(root.player.state.subtitle.delay) > 0.01
                                        ? MementoPalette.accent
                                        : MementoPalette.placeholderText
                                    font.pixelSize: 11
                                    font.bold: true
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6

                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 28
                                    radius: 8
                                    color: subMinusHover.hovered ? "#2A2F45" : "#1D2033"
                                    border.width: 1
                                    border.color: "#2E334D"

                                    Label {
                                        anchors.centerIn: parent
                                        text: "−0.1s"
                                        color: MementoPalette.text
                                        font.pixelSize: 11
                                        font.weight: Font.DemiBold
                                    }
                                    HoverHandler { id: subMinusHover; cursorShape: Qt.PointingHandCursor }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: root.player.controller.setSubtitleDelay(
                                            Math.round((root.player.state.subtitle.delay - 0.1) * 10) / 10
                                        )
                                    }
                                }

                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 28
                                    radius: 8
                                    color: subResetHover.hovered ? "#2A2F45" : "#1D2033"
                                    border.width: 1
                                    border.color: "#2E334D"

                                    Label {
                                        anchors.centerIn: parent
                                        text: qsTr("Reset")
                                        color: MementoPalette.placeholderText
                                        font.pixelSize: 11
                                        font.weight: Font.Medium
                                    }
                                    HoverHandler { id: subResetHover; cursorShape: Qt.PointingHandCursor }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: root.player.controller.setSubtitleDelay(0.0)
                                    }
                                }

                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: 28
                                    radius: 8
                                    color: subPlusHover.hovered ? "#2A2F45" : "#1D2033"
                                    border.width: 1
                                    border.color: "#2E334D"

                                    Label {
                                        anchors.centerIn: parent
                                        text: "+0.1s"
                                        color: MementoPalette.text
                                        font.pixelSize: 11
                                        font.weight: Font.DemiBold
                                    }
                                    HoverHandler { id: subPlusHover; cursorShape: Qt.PointingHandCursor }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: root.player.controller.setSubtitleDelay(
                                            Math.round((root.player.state.subtitle.delay + 0.1) * 10) / 10
                                        )
                                    }
                                }
                            }
                        }

                        /* Furigana Size */
                        ColumnLayout {
                            visible: Features.mecab
                            Layout.fillWidth: true
                            spacing: 4

                            RowLayout {
                                Layout.fillWidth: true
                                Label {
                                    text: qsTr("Furigana Size")
                                    color: MementoPalette.text
                                    font.pixelSize: 12
                                    font.weight: Font.DemiBold
                                }
                                Item { Layout.fillWidth: true }
                                Label {
                                    text: `${Math.round(MementoSettings.interfaceSubtitleFuriganaRatio * 100)}%`
                                    color: MementoPalette.accent
                                    font.pixelSize: 11
                                    font.bold: true
                                }
                            }

                            Slider {
                                id: qtFuriRatio
                                Layout.fillWidth: true
                                implicitHeight: 20
                                from: 0.28
                                to: 0.60
                                stepSize: 0.02
                                value: MementoSettings.interfaceSubtitleFuriganaRatio
                                onMoved: {
                                    const v = Math.round(value * 100) / 100;
                                    MementoSettings.interfaceSubtitleFuriganaRatio = v;
                                    KyomiBridge.updatePlayerSetting("player_furigana_ratio", String(v));
                                }

                                background: Rectangle {
                                    x: qtFuriRatio.leftPadding
                                    y: qtFuriRatio.topPadding + qtFuriRatio.availableHeight / 2 - height / 2
                                    width: qtFuriRatio.availableWidth
                                    height: 4
                                    radius: 2
                                    color: "#323752"
                                    Rectangle {
                                        width: qtFuriRatio.visualPosition * parent.width
                                        height: parent.height
                                        radius: 2
                                        color: MementoPalette.accent
                                    }
                                }

                                handle: Rectangle {
                                    x: qtFuriRatio.leftPadding + qtFuriRatio.visualPosition * (qtFuriRatio.availableWidth - width)
                                    y: qtFuriRatio.topPadding + qtFuriRatio.availableHeight / 2 - height / 2
                                    width: 14
                                    height: 14
                                    radius: 7
                                    color: "#FFFFFF"
                                    border.width: 2
                                    border.color: MementoPalette.accent
                                }
                            }
                        }

                        /* Pause on Hover Toggle */
                        RowLayout {
                            Layout.fillWidth: true

                            Label {
                                text: qsTr("Pause on Hover")
                                color: MementoPalette.text
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                            }
                            Item { Layout.fillWidth: true }

                            Rectangle {
                                implicitWidth: 38
                                implicitHeight: 20
                                radius: 10
                                color: MementoSettings.searchPauseOnHover ? MementoPalette.accent : "#2C3149"

                                Rectangle {
                                    x: MementoSettings.searchPauseOnHover ? parent.width - width - 2 : 2
                                    y: 2
                                    width: 16
                                    height: 16
                                    radius: 8
                                    color: "#FFFFFF"
                                    Behavior on x { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
                                }

                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        const next = !MementoSettings.searchPauseOnHover;
                                        MementoSettings.searchPauseOnHover = next;
                                        KyomiBridge.updatePlayerSetting("player_pause_on_hover", next ? "1" : "0");
                                    }
                                }
                            }
                        }

                        Rectangle {
                            Layout.fillWidth: true
                            height: 1
                            color: "#262B40"
                        }

                        /* More Settings in Kyomi */
                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: 32
                            radius: 8
                            color: moreSetHover.hovered ? "#2B2248" : "transparent"

                            Label {
                                anchors.centerIn: parent
                                text: qsTr("More Settings in Kyomi →")
                                color: MementoPalette.accent
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                            }

                            HoverHandler {
                                id: moreSetHover
                                cursorShape: Qt.PointingHandCursor
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    quickTweaksPopup.close();
                                    KyomiBridge.openKyomiSettings("player");
                                }
                            }
                        }
                    }
                }
            }

            /* Fullscreen Toggle */
            Rectangle {
                implicitWidth: 34
                implicitHeight: 32
                radius: 8
                color: fsHover.hovered ? "#22FFFFFF" : "transparent"

                Image {
                    anchors.centerIn: parent
                    width: 18
                    height: 18
                    source: Utils.toImageProvider(
                        root.player.state.fullscreen ? "fullscreen-exit" : "fullscreen",
                        MementoPalette.text
                    )
                }

                ToolTip.visible: fsHover.hovered
                ToolTip.text: root.player.state.fullscreen ? qsTr("Exit Fullscreen (F)") : qsTr("Fullscreen (F)")

                HoverHandler {
                    id: fsHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.player.controller.setFullscreen(!root.player.state.fullscreen)
                }
            }
        }
    }

    /* Clamped Seekbar Frame Preview Thumbnail (lazy-loaded on first seekbar hover) */
    Loader {
        id: thumbnailLoader
        property bool requested: false

        anchors.bottom: root.top
        anchors.bottomMargin: -22
        x: Math.max(
            16,
            Math.min(
                root.width - width - 16,
                22 + durationSlider.xPosition - width / 2
            )
        )

        active: MementoSettings.behaviorOscPreviewThumbnails && requested

        Connections {
            target: MementoSettings
            function onBehaviorOscPreviewThumbnailsChanged() {
                if (!MementoSettings.behaviorOscPreviewThumbnails)
                {
                    thumbnailLoader.requested = false;
                }
            }
        }

        sourceComponent: Component {
            PlayerThumbnail {
                visible: durationSlider.hovered && !durationSlider.pressed && durationSlider.cursorValue >= 0
                opacity: active ? 1 : 0
                path: root.player.state.path
                position: durationSlider.cursorValue
            }
        }
    }
}
