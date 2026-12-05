import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Ripose.Memento

Rectangle {
    id: root

    required property Player player

    readonly property real position: durationSlider.position
    readonly property bool menuOpen: audioMenu.visible || subMenu.visible

    height: 54
    color: "#E812141F"

    function makeTrackName(track) {
        let name = qsTr("Track %1").arg(track.id);
        if (track.language)
        {
            name += ` [${track.language}]`;
        }
        if (track.title)
        {
            name += ` - ${track.title}`;
        }
        return name;
    }

    Rectangle {
        anchors {
            left: parent.left
            right: parent.right
            top: parent.top
        }
        height: 1
        color: MementoPalette.border
    }

    /* Prevent mouse clicks on controls from reaching mpv */
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
    }

    RowLayout {
        id: layout

        readonly property int defaultMargin: 12

        anchors.fill: parent
        anchors.leftMargin: layout.defaultMargin
        anchors.rightMargin: layout.defaultMargin
        spacing: 4

        ToolButton {
            id: playButton
            focusPolicy: Qt.NoFocus
            visible: root.player.state.pause
            icon.name: MementoSettings.interfaceSystemIcons ? "media-playback-start" : null
            icon.source: Utils.toImageProvider("play", MementoPalette.text)
            onClicked: root.player.controller.play()
        }

        ToolButton {
            id: pauseButton
            focusPolicy: Qt.NoFocus
            visible: !root.player.state.pause
            icon.name: MementoSettings.interfaceSystemIcons ? "media-playback-pause" : null
            icon.source: Utils.toImageProvider("pause", MementoPalette.text)
            onClicked: root.player.controller.pause()
        }

        ToolButton {
            id: seekPrevButton
            focusPolicy: Qt.NoFocus
            icon.name: MementoSettings.interfaceSystemIcons ? "media-seek-backward" : null
            icon.source: Utils.toImageProvider("fast-rewind", MementoPalette.text)
            ToolTip.visible: hovered
            ToolTip.text: qsTr("Previous subtitle")
            onClicked: root.player.controller.subtitleSeek(-1, true)
        }

        ToolButton {
            id: seekNextButton
            focusPolicy: Qt.NoFocus
            icon.name: MementoSettings.interfaceSystemIcons ? "media-seek-forward" : null
            icon.source: Utils.toImageProvider("fast-forward", MementoPalette.text)
            ToolTip.visible: hovered
            ToolTip.text: qsTr("Next subtitle")
            onClicked: root.player.controller.subtitleSeek(1, true)
        }

        Label {
            id: positionLabel
            Layout.preferredWidth: durationLabel.width
            Layout.leftMargin: 6
            Layout.rightMargin: 6
            focusPolicy: Qt.NoFocus
            horizontalAlignment: Text.AlignHCenter
            color: MementoPalette.text
            font.pixelSize: 12
            text: Utils.toTimeString(durationSlider.value)
        }

        PlayerSlider {
            id: durationSlider
            Layout.fillWidth: true
            focusPolicy: Qt.NoFocus
            enabled: from !== to
            from: 0
            to: root.player.state.duration
            chapters: root.player.state.chapters
            onMoved: root.player.controller.seek(value)

            Timer {
                id: durationUpdateTimer
                interval: 250
                running: true
                repeat: true
                onTriggered: durationSlider.value = root.player.state.timePosition
            }
        }

        Label {
            id: durationLabel
            Layout.leftMargin: 6
            Layout.rightMargin: 8
            focusPolicy: Qt.NoFocus
            horizontalAlignment: Text.AlignHCenter
            color: MementoPalette.placeholderText
            font.pixelSize: 12
            text: Utils.toTimeString(root.player.state.duration)
        }

        Slider {
            id: volumeSlider
            Layout.preferredWidth: 110
            focusPolicy: Qt.NoFocus
            from: 0
            to: root.player.state.maxVolume
            value: root.player.state.volume
            onMoved: root.player.controller.setVolume(value)
        }

        Label {
            id: volumeLabel
            Layout.rightMargin: 6
            Layout.preferredWidth: 34
            focusPolicy: Qt.NoFocus
            horizontalAlignment: Text.AlignHCenter
            color: MementoPalette.placeholderText
            font.pixelSize: 11
            text: `${root.player.state.volume}%`
        }

        /* Audio track selector pill */
        Button {
            id: audioTrackBtn
            focusPolicy: Qt.NoFocus
            implicitHeight: 28
            text: qsTr("Audio")
            font.pixelSize: 11
            onClicked: audioMenu.popup(audioTrackBtn, 0, -audioMenu.implicitHeight - 4)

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

        /* Subtitle track & visibility selector pill */
        Button {
            id: subTrackBtn
            focusPolicy: Qt.NoFocus
            implicitHeight: 28
            text: root.player.showSubtitles ? qsTr("Subs") : qsTr("Subs Off")
            font.pixelSize: 11
            onClicked: subMenu.popup(subTrackBtn, 0, -subMenu.implicitHeight - 4)

            Menu {
                id: subMenu
                title: qsTr("Subtitles")

                MenuItem {
                    text: qsTr("Show Subtitles")
                    checkable: true
                    checked: root.player.showSubtitles
                    onTriggered: root.player.showSubtitles = checked
                }

                MenuItem {
                    text: qsTr("Pause on Hover")
                    checkable: true
                    checked: MementoSettings.searchPauseOnHover
                    onTriggered: MementoSettings.searchPauseOnHover = checked
                }

                MenuItem {
                    text: qsTr("Load External Subtitle...")
                    onTriggered: root.player.openSubtitleDialog()
                }

                MenuSeparator {}

                MenuItem {
                    id: subNoneItem
                    text: qsTr("Primary: None")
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
                    onObjectAdded: (index, object) => subMenu.insertItem(4 + index + 1, object)
                    onObjectRemoved: (index, object) => subMenu.removeItem(object)
                }
            }
        }

        /* Furigana quick toggle */
        Button {
            focusPolicy: Qt.NoFocus
            visible: Features.mecab
            implicitHeight: 28
            text: "あ"
            font.pixelSize: 12
            font.bold: MementoSettings.searchSubtitleFurigana
            highlighted: MementoSettings.searchSubtitleFurigana
            ToolTip.visible: hovered
            ToolTip.text: qsTr("Toggle Furigana")
            onClicked: MementoSettings.searchSubtitleFurigana = !MementoSettings.searchSubtitleFurigana
        }

        /* Dictionary search panel toggle */
        ToolButton {
            id: searchButton
            focusPolicy: Qt.NoFocus
            icon.source: Utils.toImageProvider("search", MementoSettings.windowSearch ? MementoPalette.accent : MementoPalette.text)
            ToolTip.visible: hovered
            ToolTip.text: qsTr("Dictionary Search")
            onClicked: MementoSettings.windowSearch = !MementoSettings.windowSearch
        }

        /* Transcript sidebar toggle */
        ToolButton {
            id: subtitleListButton
            focusPolicy: Qt.NoFocus
            icon.source: Utils.toImageProvider("list", MementoSettings.windowSubtitleList ? MementoPalette.accent : MementoPalette.text)
            ToolTip.visible: hovered
            ToolTip.text: qsTr("Transcript Sidebar")
            onClicked: MementoSettings.windowSubtitleList = !MementoSettings.windowSubtitleList
        }

        /* Settings button */
        ToolButton {
            id: settingsButton
            focusPolicy: Qt.NoFocus
            icon.source: Utils.toImageProvider("gear", MementoPalette.text)
            ToolTip.visible: hovered
            ToolTip.text: qsTr("Player Options (Ctrl+,)")
            onClicked: root.player.openOptions()
        }

        /* Next Episode HUD pill (bound to KyomiBridge) */
        Rectangle {
            id: nextEpPill
            visible: KyomiBridge.hasNextEpisode
            Layout.leftMargin: 4
            implicitHeight: 28
            implicitWidth: nextEpLabel.implicitWidth + 18
            radius: 14
            color: nextEpHover.hovered ? "#4C3A85" : MementoPalette.highlight
            border.width: 1
            border.color: MementoPalette.accent

            Label {
                id: nextEpLabel
                anchors.centerIn: parent
                text: qsTr("Next Ep ▸")
                font.pixelSize: 11
                font.weight: Font.DemiBold
                color: MementoPalette.highlightedText
            }

            HoverHandler {
                id: nextEpHover
                cursorShape: Qt.PointingHandCursor
            }

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: KyomiBridge.requestNextEpisode()
            }
        }

        ToolButton {
            id: fullscreenButton
            focusPolicy: Qt.NoFocus
            visible: !root.player.state.fullscreen
            icon.name: MementoSettings.interfaceSystemIcons ? "view-fullscreen" : null
            icon.source: Utils.toImageProvider("fullscreen", MementoPalette.text)
            onClicked: root.player.controller.setFullscreen(true)
        }

        ToolButton {
            id: fullscreenExitButton
            focusPolicy: Qt.NoFocus
            visible: root.player.state.fullscreen
            icon.name: MementoSettings.interfaceSystemIcons ? "view-restore" : null
            icon.source: Utils.toImageProvider("fullscreen-exit", MementoPalette.text)
            onClicked: root.player.controller.setFullscreen(false)
        }
    }

    Loader {
        anchors.bottom: root.top
        anchors.bottomMargin: 5
        x: durationSlider.x + durationSlider.xPosition - width / 2

        active: MementoSettings.behaviorOscPreviewThumbnails
        sourceComponent: Component {
            PlayerThumbnail {
                visible: durationSlider.hovered && !durationSlider.pressed
                opacity: active ? 1 : 0
                path: root.player.state.path
                position: durationSlider.cursorValue
            }
        }
    }
}
