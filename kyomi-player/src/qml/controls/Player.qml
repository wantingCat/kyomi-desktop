import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Ripose.Memento

MpvPlayer {
    id: root

    property bool showSubtitles: true
    property bool pinnedOnTop: false
    property bool loadingOverlayVisible: false
    property bool autoSkippedOp: false
    property bool autoSkippedEd: false

    readonly property bool oscVisible: controls.visible
    readonly property bool oscHovered:
        subtitleHover.hovered ||
        controlsHover.hovered ||
        topBarHover.hovered ||
        skipPillHover.hovered ||
        nextPillHover.hovered ||
        controls.menuOpen

    readonly property bool pause: root.state.pause
    property point cursorPosition: Qt.point(0, 0)

    signal auxiliarySearchRequested(string text)
    signal togglePinRequested()

    enum OscVisibility
    {
        OscAuto,
        OscVisible,
        OscHidden
    }

    property int oscVisibility: Player.OscAuto

    readonly property string activeSkipKind: {
        const t = root.state.timePosition;
        if (KyomiBridge.opStart >= 0 && KyomiBridge.opEnd > KyomiBridge.opStart + 5 &&
            t >= KyomiBridge.opStart && t < KyomiBridge.opEnd - 1.0)
        {
            return "op";
        }
        if (KyomiBridge.edStart >= 0 && KyomiBridge.edEnd > KyomiBridge.edStart + 5 &&
            t >= KyomiBridge.edStart && t < KyomiBridge.edEnd - 1.0)
        {
            return "ed";
        }
        return "";
    }

    readonly property bool showNextEpPill: {
        if (!KyomiBridge.hasNextEpisode)
        {
            return false;
        }
        const d = root.state.duration;
        const t = root.state.timePosition;
        return d > 0 && (t / d) >= KyomiBridge.watchedThreshold;
    }

    function skipActiveSegment() {
        if (root.activeSkipKind === "op" && KyomiBridge.opEnd > 0)
        {
            root.autoSkippedOp = true;
            root.controller.seek(KyomiBridge.opEnd);
            root.controller.showText(qsTr("Skipped Opening"));
        }
        else if (root.activeSkipKind === "ed" && KyomiBridge.edEnd > 0)
        {
            root.autoSkippedEd = true;
            root.controller.seek(KyomiBridge.edEnd);
            root.controller.showText(qsTr("Skipped Ending"));
        }
    }

    function showOsc() {
        if (root.oscVisibility === Player.OscHidden)
        {
            return;
        }
        controlsFadeOut.stop();
        topBarFadeOut.stop();
        controlsFadeIn.start();
        topBarFadeIn.start();
    }

    function hideOsc(force) {
        if (!force && root.oscVisibility === Player.OscVisible)
        {
            return;
        }
        controlsFadeIn.stop();
        topBarFadeIn.stop();
        controlsFadeOut.start();
        topBarFadeOut.start();
    }

    function openFileDialog() {
        if (!dialogsLoader.active)
        {
            dialogsLoader.active = true;
        }
        if (dialogsLoader.item)
        {
            dialogsLoader.item.openVideo();
        }
    }

    function openSubtitleDialog() {
        if (!dialogsLoader.active)
        {
            dialogsLoader.active = true;
        }
        if (dialogsLoader.item)
        {
            dialogsLoader.item.openSubtitle();
        }
    }

    function openSettingsInKyomi() {
        KyomiBridge.openKyomiSettings("player");
    }

    function mouseMoved(x, y) {
        root.controller.sendMouse(x, y);
        cursorTimer.restart();
    }

    onFileLoaded: {
        root.autoSkippedOp = false;
        root.autoSkippedEd = false;
        if (MementoSettings.searchHideMpvSubs)
        {
            root.controller.setSubtitleVisibility(false);
        }
    }

    Connections {
        target: KyomiBridge
        function onSkipTimesChanged() {
            root.autoSkippedOp = false;
            root.autoSkippedEd = false;
        }
        function onOsdToastRequested(text) {
            if (text && text.length > 0)
            {
                root.controller.showText(text);
            }
        }
    }

    /* One-shot auto-skip when enabled in Kyomi Settings */
    onActiveSkipKindChanged: {
        if (!KyomiBridge.autoSkipOped || root.state.pause)
        {
            return;
        }
        if (root.activeSkipKind === "op" && !root.autoSkippedOp)
        {
            root.skipActiveSegment();
        }
        else if (root.activeSkipKind === "ed" && !root.autoSkippedEd)
        {
            root.skipActiveSegment();
        }
    }

    Keys.onPressed: function(event) {
        root.controller.sendKeyPress(event.key, event.modifiers);
    }

    onCursorPositionChanged: root.mouseMoved(root.cursorPosition.x, root.cursorPosition.y)

    onOscVisibilityChanged: {
        switch (root.oscVisibility)
        {
        case Player.OscAuto:
            interactiveTimer.restart();
            break;
        case Player.OscVisible:
            root.showOsc();
            break;
        case Player.OscHidden:
            root.hideOsc();
            break;
        }
    }

    /* Keyboard shortcuts */
    Action {
        id: skipOpEdAction
        enabled: root.activeSkipKind !== ""
        shortcut: "Tab"
        onTriggered: root.skipActiveSegment()
    }

    Action {
        id: cycleOscVisibilityAction
        shortcut: MementoSettings.keybinds.profile?.oscVisibility
        onTriggered: {
            const oscVisibilityText = qsTr("OSC Visibility: %1");
            switch (root.oscVisibility)
            {
            case Player.OscAuto:
                root.oscVisibility = Player.OscVisible;
                root.controller.showText(oscVisibilityText.arg(qsTr("Visible")));
                break;
            case Player.OscVisible:
                root.oscVisibility = Player.OscHidden;
                root.controller.showText(oscVisibilityText.arg(qsTr("Hidden")));
                break;
            case Player.OscHidden:
                root.oscVisibility = Player.OscAuto;
                root.controller.showText(oscVisibilityText.arg(qsTr("Auto")));
                break;
            }
        }
    }

    Action {
        shortcut: MementoSettings.keybinds.profile?.openFile
        onTriggered: root.openFileDialog()
    }

    Action {
        shortcut: "A"
        onTriggered: {
            const next = !MementoSettings.behaviorSubtitlePause;
            MementoSettings.behaviorSubtitlePause = next;
            KyomiBridge.updatePlayerSetting("player_sub_auto_pause", next ? "1" : "0");
            root.controller.showText(next ? qsTr("Auto-Pause: ON") : qsTr("Auto-Pause: OFF"));
        }
    }

    Action {
        shortcut: "S"
        onTriggered: root.showSubtitles = !root.showSubtitles
    }

    Action {
        enabled: Features.mecab
        shortcut: "R"
        onTriggered: {
            const next = !MementoSettings.searchSubtitleFurigana;
            MementoSettings.searchSubtitleFurigana = next;
            KyomiBridge.updatePlayerSetting("player_furigana", next ? "1" : "0");
            root.controller.showText(next ? qsTr("Furigana: ON") : qsTr("Furigana: OFF"));
        }
    }

    Action {
        shortcut: "T"
        onTriggered: MementoSettings.windowSubtitleList = !MementoSettings.windowSubtitleList
    }

    Action {
        shortcut: "Ctrl+F"
        onTriggered: MementoSettings.windowSearch = !MementoSettings.windowSearch
    }

    Action {
        enabled: MementoSettings.interfaceSubtitleScale < 0.12
        shortcut: MementoSettings.keybinds.profile?.subtitleIncreaseSize
        onTriggered: {
            const next = Math.min(Math.round((MementoSettings.interfaceSubtitleScale + 0.005) * 1000) / 1000, 0.12);
            MementoSettings.interfaceSubtitleScale = next;
            KyomiBridge.updatePlayerSetting("player_sub_scale", String(next));
        }
    }

    Action {
        enabled: MementoSettings.interfaceSubtitleScale > 0.02
        shortcut: MementoSettings.keybinds.profile?.subtitleDecreaseSize
        onTriggered: {
            const next = Math.max(Math.round((MementoSettings.interfaceSubtitleScale - 0.005) * 1000) / 1000, 0.02);
            MementoSettings.interfaceSubtitleScale = next;
            KyomiBridge.updatePlayerSetting("player_sub_scale", String(next));
        }
    }

    Action {
        enabled: MementoSettings.interfaceSubtitleOffset < 0.25
        shortcut: MementoSettings.keybinds.profile?.subtitleMoveUp
        onTriggered: {
            const next = Math.min(Math.round((MementoSettings.interfaceSubtitleOffset + 0.005) * 1000) / 1000, 0.25);
            MementoSettings.interfaceSubtitleOffset = next;
            KyomiBridge.updatePlayerSetting("player_sub_offset", String(next));
        }
    }

    Action {
        enabled: MementoSettings.interfaceSubtitleOffset > 0.0
        shortcut: MementoSettings.keybinds.profile?.subtitleMoveDown
        onTriggered: {
            const next = Math.max(Math.round((MementoSettings.interfaceSubtitleOffset - 0.005) * 1000) / 1000, 0.0);
            MementoSettings.interfaceSubtitleOffset = next;
            KyomiBridge.updatePlayerSetting("player_sub_offset", String(next));
        }
    }

    Action {
        shortcut: "Ctrl+,"
        onTriggered: root.openSettingsInKyomi()
    }

    MouseArea {
        id: mouseArea
        anchors.fill: parent
        propagateComposedEvents: true
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        cursorShape: root.oscHovered ? Qt.ArrowCursor : cursorTimer.cursorShape

        onPositionChanged: function(event) {
            root.cursorPosition = Qt.point(event.x, event.y);
            event.accepted = false;
        }

        onPressed: function(event) {
            root.controller.sendMouseButton(
                event.x,
                event.y,
                event.button,
                event.modifiers,
                true
            );
        }

        onReleased: function(event) {
            root.controller.sendMouseButton(
                event.x,
                event.y,
                event.button,
                event.modifiers,
                false
            );
        }

        onCanceled: root.controller.releaseMouseButtons()

        onClicked: function(event) {
            root.forceActiveFocus();
            root.focus = false;
            root.forceActiveFocus();

            definitionPopup.clearResults();
            event.accepted = false;
        }
    }

    HoverHandler {
        id: hoverHandler
        readonly property point position: hoverHandler.point.position
        onPositionChanged: root.cursorPosition = Qt.point(position.x, position.y)
    }

    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: function(event) {
            root.controller.sendWheel(event.x, event.y, event.angleDelta);
        }
    }

    Timer {
        id: interactiveTimer
        interval: MementoSettings.behaviorOscDuration
        repeat: false
        running: false
        onTriggered: {
            if (!root.oscHovered && !definitionPopup.visible)
            {
                root.hideOsc();
            }
        }
    }

    MoveTimer {
        id: minMouseMoveTimer
        running: true
        minMovement: MementoSettings.behaviorOscMinMove
        cursorPosition: root.cursorPosition
        onMouseMoved: {
            interactiveTimer.restart();
            if (!root.oscVisible)
            {
                root.showOsc();
            }
        }
    }

    CursorTimer {
        id: cursorTimer
        player: root
    }

    onOscHoveredChanged: {
        interactiveTimer.restart();
        cursorTimer.restart();
    }

    Screensaver {
        id: screensaver
    }
    onPauseChanged: {
        if (root.state.pause)
        {
            screensaver.uninhibit();
        }
        else
        {
            screensaver.inhibit(qsTr("Playing media"));
        }
    }

    /* Auto-hiding Top Cinema Vignette Overlay */
    Item {
        id: topBar
        anchors {
            left: parent.left
            right: parent.right
            top: parent.top
        }
        height: 92
        visible: false
        opacity: 0

        OpacityAnimator on opacity {
            id: topBarFadeIn
            to: 1
            duration: Math.max(MementoSettings.behaviorOscFadeDuration, 1)
            running: false
            onStarted: topBar.visible = true
        }

        OpacityAnimator on opacity {
            id: topBarFadeOut
            to: 0
            duration: Math.max(MementoSettings.behaviorOscFadeDuration, 1)
            running: false
            onFinished: topBar.visible = false
        }

        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0.0; color: "#D6070910" }
                GradientStop { position: 0.58; color: "#66070910" }
                GradientStop { position: 1.0; color: "#00070910" }
            }
        }

        HoverHandler {
            id: topBarHover
        }

        RowLayout {
            anchors {
                left: parent.left
                right: parent.right
                top: parent.top
                leftMargin: 24
                rightMargin: 22
                topMargin: 16
            }
            spacing: 12

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                Label {
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                    text: KyomiBridge.showTitle.length > 0
                        ? KyomiBridge.showTitle
                        : (root.state.title || "Kyomi Player")
                    color: "#FFFFFF"
                    font.pixelSize: 19
                    font.weight: Font.Bold
                }

                Label {
                    visible: KyomiBridge.epKey.length > 0
                    text: qsTr("Episode %1").arg(KyomiBridge.epKey)
                    color: MementoPalette.accent
                    font.pixelSize: 13
                    font.weight: Font.DemiBold
                }
            }

            /* Transcript Drawer Toggle */
            Rectangle {
                implicitHeight: 34
                implicitWidth: transRow.implicitWidth + 22
                radius: 9
                color: MementoSettings.windowSubtitleList
                    ? "#CC3B2E68"
                    : (transHover.hovered ? "#CC1E2236" : "#9912141F")
                border.width: 1
                border.color: MementoSettings.windowSubtitleList ? MementoPalette.accent : "#384163"

                Row {
                    id: transRow
                    anchors.centerIn: parent
                    spacing: 7

                    Image {
                        width: 15
                        height: 15
                        sourceSize.width: 15
                        sourceSize.height: 15
                        anchors.verticalCenter: parent.verticalCenter
                        source: Utils.toImageProvider(
                            "list",
                            MementoSettings.windowSubtitleList
                                ? MementoPalette.highlightedText
                                : MementoPalette.text
                        )
                    }

                    Label {
                        anchors.verticalCenter: parent.verticalCenter
                        text: qsTr("Transcript")
                        color: MementoSettings.windowSubtitleList ? "#FFFFFF" : MementoPalette.text
                        font.pixelSize: 12
                        font.weight: Font.Medium
                    }
                }

                HoverHandler {
                    id: transHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: MementoSettings.windowSubtitleList = !MementoSettings.windowSubtitleList
                }
            }

            /* Manual Dictionary Search Toggle */
            Rectangle {
                implicitWidth: 34
                implicitHeight: 34
                radius: 9
                color: MementoSettings.windowSearch
                    ? "#CC3B2E68"
                    : (topSearchHover.hovered ? "#CC1E2236" : "#9912141F")
                border.width: 1
                border.color: MementoSettings.windowSearch ? MementoPalette.accent : "#384163"

                Image {
                    anchors.centerIn: parent
                    width: 16
                    height: 16
                    sourceSize.width: 16
                    sourceSize.height: 16
                    source: Utils.toImageProvider(
                        "search",
                        MementoSettings.windowSearch
                            ? MementoPalette.highlightedText
                            : MementoPalette.text
                    )
                }

                ToolTip.visible: topSearchHover.hovered
                ToolTip.text: qsTr("Dictionary Search (Ctrl+F)")

                HoverHandler {
                    id: topSearchHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: MementoSettings.windowSearch = !MementoSettings.windowSearch
                }
            }

            /* Pin Window on Top Toggle */
            Rectangle {
                implicitWidth: 34
                implicitHeight: 34
                radius: 9
                color: root.pinnedOnTop
                    ? "#CC3B2E68"
                    : (pinHover.hovered ? "#CC1E2236" : "#9912141F")
                border.width: 1
                border.color: root.pinnedOnTop ? MementoPalette.accent : "#384163"

                Image {
                    anchors.centerIn: parent
                    width: 15
                    height: 15
                    sourceSize.width: 15
                    sourceSize.height: 15
                    source: Utils.toImageProvider(
                        "window",
                        root.pinnedOnTop
                            ? MementoPalette.highlightedText
                            : MementoPalette.text
                    )
                }

                ToolTip.visible: pinHover.hovered
                ToolTip.text: root.pinnedOnTop ? qsTr("Unpin Window") : qsTr("Keep Window on Top")

                HoverHandler {
                    id: pinHover
                    cursorShape: Qt.PointingHandCursor
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.togglePinRequested()
                }
            }
        }
    }

    Item {
        id: itemCursorSubtitleShow

        readonly property bool show: hoverCursorSubtitleShow.hovered ||
                                     subtitleHover.hovered ||
                                     subtitleText.hoverIndex !== -1 ||
                                     controlsHover.hovered

        anchors {
            left: root.left
            right: root.right
            bottom: root.bottom
        }
        height: root.height * 0.25
        focusPolicy: Qt.NoFocus
        visible: MementoSettings.behaviorSubtitleCursorShow

        HoverHandler {
            id: hoverCursorSubtitleShow
        }
    }

    Item {
        id: itemCursorSecondarySubtitleShow

        readonly property bool show: hoverCursorSecondarySubtitleShow.hovered

        anchors {
            left: root.left
            right: root.right
            top: root.top
        }
        height: root.height * 0.25
        focusPolicy: Qt.NoFocus
        visible: MementoSettings.behaviorSecondarySubtitleCursorShow

        HoverHandler {
            id: hoverCursorSecondarySubtitleShow
        }

        function updateSeconarySubtitleVisibility() {
            if (itemCursorSecondarySubtitleShow.visible)
            {
                root.controller.setSecondarySubtitleVisibility(show);
            }
        }

        onShowChanged: updateSeconarySubtitleVisibility()
        onVisibleChanged: updateSeconarySubtitleVisibility()
    }

    /* Redesigned Tokyo Night Glass Yomitan Hover Popup */
    Popup {
        id: definitionPopup

        property point cursorAtSearch: Qt.point(0, 0)
        property int lastHoverIndex: -1

        readonly property int playerWidth: root.width
        readonly property int playerHeight: root.height
        readonly property bool paused: root.state.pause
        readonly property real position: controls.position

        readonly property bool shouldOpen: dictionarySearch.terms.length > 0 || dictionarySearch.kanji

        x: {
            let idealPosition = cursorAtSearch.x - (width / 2);
            idealPosition = Math.max(idealPosition, 12);
            idealPosition = Math.min(idealPosition, root.width - width - 12);
            return idealPosition;
        }
        y: {
            let idealPosition = subtitleText.y - height - 10;
            if (idealPosition < 12)
            {
                idealPosition = subtitleText.y + subtitleText.height + 10;
            }
            return idealPosition;
        }
        width: MementoSettings.interfacePopupWidth
        height: MementoSettings.interfacePopupHeight
        padding: 0
        closePolicy: Popup.NoAutoClose

        background: Rectangle {
            color: "#F212141F"
            border.color: "#384163"
            border.width: 1
            radius: 14
        }

        onShouldOpenChanged: definitionPopup.shouldOpen ? definitionPopup.open() : definitionPopup.close()
        onOpened: {
            const popupFits = x >= 0 &&
                            y >= 0 &&
                            x + width <= parent.width &&
                            y + height <= parent.height;
            if (!popupFits)
            {
                definitionPopup.close();
            }
        }
        onClosed: {
            definitionPopup.clearResults();
            interactiveTimer.restart();
        }

        onPlayerWidthChanged: definitionPopup.clearResults()
        onPlayerHeightChanged: definitionPopup.clearResults()
        onPausedChanged: definitionPopup.clearResults()
        onPositionChanged: definitionPopup.clearResults()

        function updateSelection() {
            if (dictionarySearch.terms.length === 0 &&
                dictionarySearch.kanji === null)
            {
                subtitleText.clearSelection();
                return;
            }
            let selectionLength = 0;
            if (dictionarySearch.terms.length > 0)
            {
                selectionLength =
                    dictionarySearch.terms[0].clozeBody.length;
            }
            else if (dictionarySearch.kanji !== null)
            {
                selectionLength = 1;
            }
            subtitleText.select(
                subtitleText.hoverIndex,
                subtitleText.hoverIndex + selectionLength
            );
        }

        Connections {
            target: dictionarySearch

            function onKanjiChanged() {
                definitionPopup.updateSelection();
            }

            function onTermsChanged() {
                definitionPopup.updateSelection();
                if (dictionarySearch.terms.length > 0)
                {
                    const subDelay = root.state.subtitle ? root.state.subtitle.delay : 0.0;
                    const subStart = root.state.subtitle && root.state.subtitle.startTime >= 0
                        ? (root.state.subtitle.startTime + subDelay)
                        : -1.0;
                    const subEnd = root.state.subtitle && root.state.subtitle.endTime > 0
                        ? (root.state.subtitle.endTime + subDelay)
                        : -1.0;
                    KyomiBridge.updatePlaybackSnapshot(
                        root.state.path,
                        root.state.timePosition,
                        subStart,
                        subEnd,
                        root.state.aid
                    );
                    KyomiBridge.recordLookup(
                        dictionarySearch.terms[0],
                        subtitleText.text,
                        root.state.timePosition
                    );
                }
            }
        }

        Loader {
            id: definitionPageLoader
            property bool loaded: false

            anchors.fill: parent
            anchors.margins: 2
            active: loaded || definitionPopup.opened || definitionPopup.shouldOpen
            onLoaded: loaded = true

            sourceComponent: Component {
                DefinitionPage {
                    anchors.fill: parent
                    search: dictionarySearch
                    onClosePressed: definitionPopup.clearResults()
                }
            }
        }

        DictionarySearch {
            id: dictionarySearch
        }

        Timer {
            id: definitionPopupTimer
            interval: MementoSettings.searchDelay
            running: false
            repeat: false
            onTriggered: {
                if (subtitleText.hoverIndex !== definitionPopup.lastHoverIndex)
                {
                    return;
                }
                else if (!root.state.pause && MementoSettings.searchPauseOnHover)
                {
                    return;
                }

                Qt.callLater(definitionPopup.search, subtitleText.hoverIndex);
            }
        }

        function startSearchTimer() {
            if (subtitleText.hoverIndex === definitionPopup.lastHoverIndex)
            {
                return;
            }
            definitionPopup.lastHoverIndex = subtitleText.hoverIndex;
            if (subtitleText.hoverIndex < 0)
            {
                return;
            }
            if (!root.state.pause && MementoSettings.searchPauseOnHover)
            {
                return;
            }
            definitionPopupTimer.restart();
        }

        function search(index) {
            if (index < 0 || index >= subtitleText.text.length)
            {
                return;
            }

            definitionPopup.cursorAtSearch = root.cursorPosition;
            if (definitionPageLoader.item)
            {
                definitionPageLoader.item.resetStack();
            }

            const text = subtitleText.text;
            const query = text.substring(index);
            dictionarySearch.searchTerms(query, text, index);
            dictionarySearch.searchKanji(text.charAt(index), text, index);
        }

        function clearResults() {
            definitionPopup.lastHoverIndex = -1;
            if (definitionPageLoader.item)
            {
                definitionPageLoader.item.resetStack();
            }
            dictionarySearch.clearResults();
        }
    }

    /* Interactive Japanese Subtitles + Furigana */
    SubtitleText {
        id: subtitleText

        readonly property var regexFilter: Utils.safeRegex(MementoSettings.searchRemoveRegex, "g")

        function toggleMpvSubs() {
            if (!MementoSettings.searchHideMpvSubs)
            {
                return;
            }
            root.controller.setSubtitleVisibility(!subtitleText.visible);
        }

        anchors {
            horizontalCenter: root.horizontalCenter
            bottom: root.bottom

            bottomMargin: {
                let minValue = controls.visible ? controls.height - 6 : 18;
                let maxValue = root.height - subtitleText.height;
                let margin = root.height * MementoSettings.interfaceSubtitleOffset;
                margin = Math.max(margin, minValue);
                margin = Math.min(margin, maxValue);
                return margin;
            }
        }

        Behavior on anchors.bottomMargin { NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }

        transformOrigin: Item.Bottom
        scale: subtitleText.width > root.width ? (root.width / subtitleText.width) : 1.0

        font.family: MementoSettings.interfaceSubtitleFont.family
        font.bold: MementoSettings.interfaceSubtitleFont.bold
        font.italic: MementoSettings.interfaceSubtitleFont.italic
        font.underline: MementoSettings.interfaceSubtitleFont.underline
        font.pixelSize: root.height * MementoSettings.interfaceSubtitleScale
        font.weight: MementoSettings.interfaceSubtitleFont.weight
        font.overline: MementoSettings.interfaceSubtitleFont.overline
        font.strikeout: MementoSettings.interfaceSubtitleFont.strikeout
        font.letterSpacing: MementoSettings.interfaceSubtitleFont.letterSpacing
        font.wordSpacing: MementoSettings.interfaceSubtitleFont.wordSpacing
        font.kerning: MementoSettings.interfaceSubtitleFont.kerning
        font.preferShaping: MementoSettings.interfaceSubtitleFont.preferShaping
        font.hintingPreference: MementoSettings.interfaceSubtitleFont.hintingPreference
        font.styleName: MementoSettings.interfaceSubtitleFont.styleName

        color: MementoSettings.interfaceSubtitleColor
        background: MementoSettings.interfaceSubtitleBackground
        stroke: MementoSettings.interfaceSubtitleStrokeColor
        strokeSize: MementoSettings.interfaceSubtitleStroke
        lineSpacing: MementoSettings.interfaceSubtitleLineSpacing
        furiganaRatio: MementoSettings.interfaceSubtitleFuriganaRatio

        text: {
            let text = root.state.subtitle.text.replace(subtitleText.regexFilter, "");
            if (MementoSettings.searchReplaceNewlines)
            {
                text = text.replace(/\n/g, MementoSettings.searchReplaceNewlinesWith);
            }
            return text;
        }

        visible: {
            if (!root.showSubtitles)
            {
                return false;
            }

            if (MementoSettings.searchHideSubs && !root.state.pause)
            {
                return false;
            }

            if (MementoSettings.behaviorSubtitleCursorShow)
            {
                return itemCursorSubtitleShow.show;
            }

            return true;
        }

        onVisibleChanged: subtitleText.toggleMpvSubs()
        Connections {
            target: MementoSettings
            function onSearchHideMpvSubsChanged() {
                subtitleText.toggleMpvSubs();
            }
        }

        Clipboard {
            id: clipboard
        }
        onDoubleClicked: clipboard.setText(text)

        HoverHandler {
            id: subtitleHover

            onHoveredChanged: {
                if (subtitleHover.hovered && MementoSettings.searchPauseOnHover)
                {
                    root.controller.pause();
                }
            }
        }

        onHoverIndexChanged: {
            switch (MementoSettings.searchMethod)
            {
            case MementoSetting.SearchMethodHover:
                definitionPopup.startSearchTimer();
                break;

            case MementoSetting.SearchMethodModifier:
                if (KeyTracker.modifierHeld(MementoSettings.searchModifier))
                {
                    Qt.callLater(definitionPopup.search, subtitleText.hoverIndex);
                }
                break;
            }
        }
        onMiddleClicked: {
            if (MementoSettings.searchMiddleMouseScan)
            {
                Qt.callLater(definitionPopup.search, subtitleText.hoverIndex);
            }
        }

        Connections {
            target: KeyTracker
            function onModifiersChanged() {
                if (MementoSettings.searchMethod === MementoSetting.SearchMethodModifier &&
                        subtitleHover.hovered &&
                        KeyTracker.modifierHeld(MementoSettings.searchModifier))
                {
                    Qt.callLater(definitionPopup.search, subtitleText.hoverIndex);
                }
            }
        }
    }

    /* Smart Bottom-Right Pills: Skip Opening / Ending [Tab] & Next Episode */
    Column {
        anchors {
            right: parent.right
            bottom: parent.bottom
            rightMargin: 24
            bottomMargin: controls.visible ? 104 : 26
        }
        spacing: 10

        Behavior on anchors.bottomMargin { NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }

        /* Skip Opening / Ending Pill */
        Rectangle {
            id: skipOpEdPill
            anchors.right: parent.right
            visible: KyomiBridge.skipOpedButton && root.activeSkipKind !== ""
            implicitHeight: 38
            implicitWidth: skipRow.implicitWidth + 28
            radius: 19
            color: skipPillHover.hovered ? "#EA261F42" : "#D612141F"
            border.width: 1.5
            border.color: skipPillHover.hovered ? "#C4B5FD" : MementoPalette.accent

            Row {
                id: skipRow
                anchors.centerIn: parent
                spacing: 10

                Label {
                    anchors.verticalCenter: parent.verticalCenter
                    text: root.activeSkipKind === "ed" ? qsTr("Skip Ending") : qsTr("Skip Opening")
                    color: "#FFFFFF"
                    font.pixelSize: 13
                    font.weight: Font.DemiBold
                }

                Rectangle {
                    anchors.verticalCenter: parent.verticalCenter
                    implicitWidth: tabKeyLbl.implicitWidth + 12
                    implicitHeight: 21
                    radius: 6
                    color: "#222638"
                    border.width: 1
                    border.color: "#4B5278"

                    Label {
                        id: tabKeyLbl
                        anchors.centerIn: parent
                        text: "Tab"
                        color: "#C4B5FD"
                        font.pixelSize: 10
                        font.bold: true
                    }
                }
            }

            HoverHandler {
                id: skipPillHover
                cursorShape: Qt.PointingHandCursor
            }

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: root.skipActiveSegment()
            }
        }

        /* Next Episode Pill */
        Rectangle {
            id: nextEpPill
            anchors.right: parent.right
            visible: root.showNextEpPill
            implicitHeight: 36
            implicitWidth: nextEpLbl.implicitWidth + 26
            radius: 18
            color: nextPillHover.hovered ? "#EE4C3A85" : "#D63B2E68"
            border.width: 1.5
            border.color: MementoPalette.accent

            Label {
                id: nextEpLbl
                anchors.centerIn: parent
                text: qsTr("Next Episode ▸")
                color: "#FFFFFF"
                font.pixelSize: 13
                font.weight: Font.DemiBold
            }

            HoverHandler {
                id: nextPillHover
                cursorShape: Qt.PointingHandCursor
            }

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: KyomiBridge.requestNextEpisode()
            }
        }
    }

    PlayerControls {
        id: controls
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        visible: false
        player: root

        OpacityAnimator on opacity {
            id: controlsFadeIn
            to: 1
            duration: Math.max(MementoSettings.behaviorOscFadeDuration, 1)
            running: false
            onStarted: controls.visible = true
        }

        OpacityAnimator on opacity {
            id: controlsFadeOut
            to: 0
            duration: Math.max(MementoSettings.behaviorOscFadeDuration, 1)
            running: false
            onFinished: controls.visible = false
        }

        HoverHandler {
            id: controlsHover
        }
    }

    /* Animated Kyomi Primary Logo loading overlay (fades out once video renders) */
    Rectangle {
        id: loadingOverlay
        anchors.fill: parent
        z: 50
        color: "#090B12"
        opacity: root.loadingOverlayVisible ? 1.0 : 0.0
        visible: opacity > 0.01

        Behavior on opacity {
            NumberAnimation {
                duration: 180
                easing.type: Easing.OutCubic
            }
        }

        Column {
            anchors.centerIn: parent
            spacing: 16

            KyomiLoadingLogo {
                anchors.horizontalCenter: parent.horizontalCenter
                size: 96
                animating: loadingOverlay.visible && root.loadingOverlayVisible
            }

            Label {
                anchors.horizontalCenter: parent.horizontalCenter
                text: {
                    if (KyomiBridge.showTitle.length > 0 && KyomiBridge.epKey.length > 0)
                    {
                        return `${KyomiBridge.showTitle} · Ep ${KyomiBridge.epKey}`;
                    }
                    return qsTr("Loading episode…");
                }
                color: "#A9B1D6"
                font.pixelSize: 13
                font.weight: Font.Medium
            }
        }
    }

    Loader {
        id: dialogsLoader
        active: false
        source: Qt.resolvedUrl("PlayerDialogs.qml")

        Connections {
            target: dialogsLoader.item
            function onFilesSelected(files) {
                root.controller.loadFile(files);
            }
            function onSubtitleSelected(file) {
                root.controller.loadSubtitle(file);
            }
        }
    }
}
