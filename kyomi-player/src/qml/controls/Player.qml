import QtQuick
import QtQuick.Controls
import Ripose.Memento

MpvPlayer {
    id: root

    property bool showSubtitles: true

    readonly property bool oscVisible: controls.visible
    readonly property bool oscHovered:
        subtitleHover.hovered ||
        controlsHover.hovered ||
        controls.menuOpen

    readonly property bool pause: root.state.pause

    property point cursorPosition: Qt.point(0, 0)

    signal auxiliarySearchRequested(string text)

    enum OscVisibility
    {
        OscAuto,
        OscVisible,
        OscHidden
    }

    property int oscVisibility: Player.OscAuto

    function showOsc() {
        if (root.oscVisibility === Player.OscHidden)
        {
            return;
        }
        controlsFadeOut.stop();
        controlsFadeIn.start();
    }

    function hideOsc(force) {
        if (!force && root.oscVisibility === Player.OscVisible)
        {
            return;
        }
        controlsFadeIn.stop();
        controlsFadeOut.start();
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

    function openOptions() {
        if (!optionsWindowLoader.active)
        {
            optionsWindowLoader.active = true;
        }
        if (optionsWindowLoader.item)
        {
            optionsWindowLoader.item.show();
            optionsWindowLoader.item.raise();
            optionsWindowLoader.item.requestActivate();
        }
    }

    function mouseMoved(x, y) {
        root.controller.sendMouse(x, y);
        cursorTimer.restart();
    }

    onFileLoaded: {
        if (MementoSettings.searchHideMpvSubs)
        {
            root.controller.setSubtitleVisibility(false);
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

    /* Core keyboard shortcuts preserved without traditional MenuBar */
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
        shortcut: MementoSettings.keybinds.profile?.subtitleAutoPause
        onTriggered: MementoSettings.behaviorSubtitlePause = !MementoSettings.behaviorSubtitlePause
    }

    Action {
        shortcut: MementoSettings.keybinds.profile?.subtitleShow
        onTriggered: root.showSubtitles = !root.showSubtitles
    }

    Action {
        enabled: Features.mecab
        shortcut: MementoSettings.keybinds.profile?.subtitleFurigana
        onTriggered: MementoSettings.searchSubtitleFurigana = !MementoSettings.searchSubtitleFurigana
    }

    Action {
        enabled: MementoSettings.interfaceSubtitleScale < 1.0
        shortcut: MementoSettings.keybinds.profile?.subtitleIncreaseSize
        onTriggered: MementoSettings.interfaceSubtitleScale =
                     Math.min(MementoSettings.interfaceSubtitleScale + 0.005, 1.0)
    }

    Action {
        enabled: MementoSettings.interfaceSubtitleScale > 0.001
        shortcut: MementoSettings.keybinds.profile?.subtitleDecreaseSize
        onTriggered: MementoSettings.interfaceSubtitleScale =
                     Math.max(MementoSettings.interfaceSubtitleScale - 0.005, 0.001)
    }

    Action {
        enabled: MementoSettings.interfaceSubtitleOffset < 1.0
        shortcut: MementoSettings.keybinds.profile?.subtitleMoveUp
        onTriggered: MementoSettings.interfaceSubtitleOffset =
                     Math.min(MementoSettings.interfaceSubtitleOffset + 0.005, 1.0)
    }

    Action {
        enabled: MementoSettings.interfaceSubtitleOffset > 0.0
        shortcut: MementoSettings.keybinds.profile?.subtitleMoveDown
        onTriggered: MementoSettings.interfaceSubtitleOffset =
                     Math.max(MementoSettings.interfaceSubtitleOffset - 0.005, 0.0)
    }

    Action {
        shortcut: MementoSettings.keybinds.profile?.showSearch
        onTriggered: MementoSettings.windowSearch = !MementoSettings.windowSearch
    }

    Action {
        shortcut: MementoSettings.keybinds.profile?.showSubtitleList
        onTriggered: MementoSettings.windowSubtitleList = !MementoSettings.windowSubtitleList
    }

    Action {
        shortcut: "Ctrl+,"
        onTriggered: root.openOptions()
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
            idealPosition = Math.max(idealPosition, 8);
            idealPosition = Math.min(idealPosition, root.width - width - 8);
            return idealPosition;
        }
        y: {
            let idealPosition = subtitleText.y - height - 6;
            if (idealPosition < 8)
            {
                idealPosition = subtitleText.y + subtitleText.height + 6;
            }
            return idealPosition;
        }
        width: MementoSettings.interfacePopupWidth
        height: MementoSettings.interfacePopupHeight
        padding: 0
        closePolicy: Popup.NoAutoClose

        background: Rectangle {
            color: MementoPalette.window
            border.color: MementoPalette.border
            border.width: 1
            radius: 10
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

        Item {
            anchors.fill: parent
            anchors.margins: 1

            DefinitionPage {
                id: definitionPage
                anchors.fill: parent
                search: dictionarySearch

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
                                subtitleText.hoverIndex + selectionLength);
                }

                onClosePressed: definitionPopup.clearResults()

                Connections {
                    target: dictionarySearch

                    function onKanjiChanged() {
                        definitionPage.updateSelection();
                    }

                    function onTermsChanged() {
                        definitionPage.updateSelection();
                        if (dictionarySearch.terms.length > 0)
                        {
                            KyomiBridge.recordLookup(
                                dictionarySearch.terms[0],
                                subtitleText.text,
                                root.state.timePosition
                            );
                        }
                    }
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
                else if (!root.state.pause)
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
            else if (!root.state.pause)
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
            definitionPage.resetStack();

            const text = subtitleText.text;
            const query = text.substring(index);
            dictionarySearch.searchTerms(query, text, index);
            dictionarySearch.searchKanji(text.charAt(index), text, index);
        }

        function clearResults() {
            definitionPopup.lastHoverIndex = -1;
            definitionPage.resetStack();
            dictionarySearch.clearResults();
        }
    }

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
                let minValue = controls.visible ? controls.height + 8 : 0;
                let maxValue = root.height - subtitleText.height;
                let margin = root.height * MementoSettings.interfaceSubtitleOffset;
                margin = Math.max(margin, minValue);
                margin = Math.min(margin, maxValue);
                return margin;
            }
        }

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
                    root.controller.pause()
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

    Loader {
        id: optionsWindowLoader
        active: false
        source: Qt.resolvedUrl("../options/OptionsWindow.qml")
    }
}
