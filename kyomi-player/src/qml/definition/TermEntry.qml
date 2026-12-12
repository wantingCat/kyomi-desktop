import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Ripose.Memento

Item {
    id: root

    required property Term term
    required property color canvasColor

    signal searchRequested(query: string)
    signal kanjiClicked(expression: string, index: int)

    readonly property string kyomiStatus: KyomiBridge.wordStatus(root.term, KyomiBridge.revision)
    readonly property int kyomiLookups: KyomiBridge.lookupCount(root.term, KyomiBridge.revision)
    readonly property double kyomiAnkiNoteId: KyomiBridge.ankiNoteId(root.term, KyomiBridge.revision)
    readonly property bool kyomiAnkiMining: KyomiBridge.isMiningAnki(root.term, KyomiBridge.revision)
    readonly property string contextSentence: {
        if (!root.term)
        {
            return "";
        }
        return (root.term.clozePrefix || "") +
               (root.term.clozeBody || "") +
               (root.term.clozeSuffix || "");
    }

    implicitHeight: rootLayout.implicitHeight

    function setStatus(status) {
        if (!root.term || !KyomiBridge.connected)
        {
            return;
        }
        KyomiBridge.setWordStatus(root.term, status, root.contextSentence, 0.0);
    }

    function trackTerm() {
        root.setStatus("learning");
    }

    function mineTerm() {
        if (!root.term || !KyomiBridge.connected || !KyomiBridge.ankiEnabled)
        {
            return;
        }
        if (root.kyomiAnkiMining || root.kyomiAnkiNoteId > 0)
        {
            return;
        }
        KyomiBridge.mineToAnki(root.term, root.contextSentence);
    }

    AudioFiles {
        id: audioFiles
        settings: MementoSettings
        term: root.term
        onLoadStateChanged: {
            if (!root.term?.autoPlay ||
                    audioFiles.loadState !== AudioFiles.Loaded ||
                    audioFiles.files.length === 0)
            {
                return;
            }
            audioButton.clicked();
            root.term.autoPlay = false;
        }
    }

    ColumnLayout {
        id: rootLayout
        anchors.fill: parent
        spacing: 6

        RowLayout {
            id: topLayout
            Layout.fillWidth: true
            spacing: 8

            ColumnLayout {
                Layout.alignment: Qt.AlignLeft | Qt.AlignTop
                spacing: 0

                SelectableLabel {
                    Layout.alignment: Qt.AlignHCenter
                    visible: text.length > 0

                    font.family: MementoSettings.interfaceSearchReadingFont.family
                    font.italic: MementoSettings.interfaceSearchReadingFont.italic
                    font.underline: MementoSettings.interfaceSearchReadingFont.underline
                    font.pointSize: MementoSettings.interfaceSearchReadingFont.pointSize
                    font.weight: MementoSettings.interfaceSearchReadingFont.weight
                    font.overline: MementoSettings.interfaceSearchReadingFont.overline
                    font.strikeout: MementoSettings.interfaceSearchReadingFont.strikeout
                    font.letterSpacing: MementoSettings.interfaceSearchReadingFont.letterSpacing
                    font.wordSpacing: MementoSettings.interfaceSearchReadingFont.wordSpacing
                    font.kerning: MementoSettings.interfaceSearchReadingFont.kerning
                    font.preferShaping: MementoSettings.interfaceSearchReadingFont.preferShaping
                    font.hintingPreference: MementoSettings.interfaceSearchReadingFont.hintingPreference
                    font.styleName: MementoSettings.interfaceSearchReadingFont.styleName
                    color: MementoPalette.placeholderText

                    text: root.term?.reading ?? ""
                }

                ExpressionLabel {
                    Layout.alignment: Qt.AlignHCenter
                    visible: text.length > 0

                    font.family: MementoSettings.interfaceSearchExpressionFont.family
                    font.italic: MementoSettings.interfaceSearchExpressionFont.italic
                    font.underline: MementoSettings.interfaceSearchExpressionFont.underline
                    font.pointSize: MementoSettings.interfaceSearchExpressionFont.pointSize
                    font.weight: MementoSettings.interfaceSearchExpressionFont.weight
                    font.overline: MementoSettings.interfaceSearchExpressionFont.overline
                    font.strikeout: MementoSettings.interfaceSearchExpressionFont.strikeout
                    font.letterSpacing: MementoSettings.interfaceSearchExpressionFont.letterSpacing
                    font.wordSpacing: MementoSettings.interfaceSearchExpressionFont.wordSpacing
                    font.kerning: MementoSettings.interfaceSearchExpressionFont.kerning
                    font.preferShaping: MementoSettings.interfaceSearchExpressionFont.preferShaping
                    font.hintingPreference: MementoSettings.interfaceSearchExpressionFont.hintingPreference
                    font.styleName: MementoSettings.interfaceSearchExpressionFont.styleName

                    expression: root.term?.expression ?? ""
                    onKanjiClicked: (expression, index) => root.kanjiClicked(expression, index)
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                spacing: 4

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 4

                    Item {
                        Layout.fillWidth: true
                    }

                    /* Live lookup counter badge (`N×`) */
                    Rectangle {
                        visible: root.kyomiLookups > 0
                        implicitHeight: 24
                        implicitWidth: lookupLabel.implicitWidth + 12
                        radius: 12
                        color: MementoPalette.alternateBase
                        border.width: 1
                        border.color: MementoPalette.border

                        Label {
                            id: lookupLabel
                            anchors.centerIn: parent
                            text: `${root.kyomiLookups}×`
                            font.pixelSize: 11
                            font.bold: true
                            color: MementoPalette.accent
                        }
                    }

                    /* Kyomi 1-Click Background Anki Mining Pill (`+ Anki` / `Mining…` / `Anki ✓`) */
                    Rectangle {
                        id: ankiPill
                        visible: KyomiBridge.connected && KyomiBridge.ankiEnabled
                        readonly property bool isMined: root.kyomiAnkiNoteId > 0
                        readonly property bool isMining: root.kyomiAnkiMining

                        implicitHeight: 24
                        implicitWidth: ankiPillLabel.implicitWidth + 14
                        radius: 12
                        color: isMined ? "#15362D" :
                               (isMining ? "#2B2444" :
                                (ankiHover.hovered ? "#253A5E" : "#18243A"))
                        border.width: 1
                        border.color: isMined ? "#34D399" :
                                      (isMining ? "#A78BFA" : "#38BDF8")

                        Label {
                            id: ankiPillLabel
                            anchors.centerIn: parent
                            text: ankiPill.isMined ? "Anki ✓" :
                                  (ankiPill.isMining ? "Mining…" : "+ Anki")
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                            color: ankiPill.isMined ? "#6EE7B7" :
                                   (ankiPill.isMining ? "#DDD6FE" : "#BAE6FD")
                        }

                        HoverHandler {
                            id: ankiHover
                            cursorShape: (ankiPill.isMined || ankiPill.isMining) ?
                                         Qt.ArrowCursor : Qt.PointingHandCursor
                        }

                        MouseArea {
                            anchors.fill: parent
                            enabled: !ankiPill.isMined && !ankiPill.isMining
                            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                            onClicked: root.mineTerm()
                        }
                    }

                    /* Kyomi Immersion Pills: Learning / Known / Ignore */
                    Repeater {
                        model: KyomiBridge.connected ? [
                            {
                                key: "learning",
                                label: root.kyomiStatus === "learning" ? "● Learning" : "Learning",
                                activeBg: "#FBBF24",
                                activeBorder: "#FBBF24",
                                activeText: "#0B0D14"
                            },
                            {
                                key: "known",
                                label: root.kyomiStatus === "known" ? "✓ Known" : "Known",
                                activeBg: "#34D399",
                                activeBorder: "#34D399",
                                activeText: "#0B0D14"
                            },
                            {
                                key: "ignored",
                                label: "✕",
                                activeBg: "#3A1E28",
                                activeBorder: "#F87171",
                                activeText: "#FCA5A5"
                            }
                        ] : []

                        delegate: Rectangle {
                            id: statusPill
                            required property var modelData
                            readonly property bool isActive: root.kyomiStatus === modelData.key

                            implicitHeight: 24
                            implicitWidth: pillText.implicitWidth + 14
                            radius: 12
                            color: isActive ? modelData.activeBg :
                                   (pillHover.hovered ? MementoPalette.midlight : MementoPalette.alternateBase)
                            border.width: 1
                            border.color: isActive ? modelData.activeBorder : MementoPalette.border

                            Label {
                                id: pillText
                                anchors.centerIn: parent
                                text: statusPill.modelData.label
                                font.pixelSize: 11
                                font.weight: statusPill.isActive ? Font.DemiBold : Font.Normal
                                color: statusPill.isActive ?
                                       statusPill.modelData.activeText :
                                       MementoPalette.text
                            }

                            HoverHandler {
                                id: pillHover
                                cursorShape: Qt.PointingHandCursor
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.setStatus(statusPill.modelData.key)
                            }
                        }
                    }

                    ToolButton {
                        id: audioButton

                        property int pendingPlayCount: 0
                        readonly property bool loading: pendingPlayCount > 0

                        function play(audioFile) {
                            if (!audioFile?.exists)
                            {
                                return;
                            }

                            ++pendingPlayCount;
                            AudioPlayer.play(audioFile.url, audioFile.skipHash)
                                .then(
                                    function(result)
                                    {
                                        pendingPlayCount = Math.max(
                                            0, pendingPlayCount - 1
                                        );
                                        if (audioFile)
                                        {
                                            audioFile.exists = result;
                                        }
                                    }
                                );
                        }

                        focusPolicy: Qt.NoFocus

                        enabled: !audioButton.loading &&
                                 audioFiles.loadState === AudioFiles.Loaded &&
                                 audioFiles.files.length > 0

                        icon.source: {
                            if (audioFiles.loadState !== AudioFiles.Loaded ||
                                    (audioFiles.files.length > 0 && audioFiles.files[0].exists))
                            {
                                return Utils.toImageProvider("volume-on", MementoPalette.text);
                            }
                            return Utils.toImageProvider("volume-off", MementoPalette.placeholderText);
                        }

                        onClicked: {
                            if (audioFiles.files.length === 0 ||
                                    !audioFiles.files[0].exists)
                            {
                                return;
                            }
                            audioButton.play(audioFiles.files[0]);
                        }

                        ContextMenu.menu: Menu {
                            id: audioButtonMenu

                            Instantiator {
                                model: audioFiles.files

                                delegate: MenuItem {
                                    text: modelData.name
                                    enabled: modelData.exists
                                    icon.source: Utils.toImageProvider(modelData.exists ? "volume-on" : "volume-off", MementoPalette.text)
                                    onTriggered: {
                                        audioButton.play(modelData);
                                    }
                                }

                                onObjectAdded: (index, object) => audioButtonMenu.insertItem(index, object)
                                onObjectRemoved: (index, object) => audioButtonMenu.removeItem(object)
                            }
                        }
                    }

                    ToolButton {
                        id: collapseButton
                        focusPolicy: Qt.NoFocus
                        visible: !root.term?.collapsed ?? false
                        icon.name: MementoSettings.interfaceSystemIcons ? "go-down" : null
                        icon.source: Utils.toImageProvider("arrow-drop-down", MementoPalette.text)
                        onClicked: if (root.term) root.term.collapsed = true
                    }

                    ToolButton {
                        id: uncollapseButton
                        focusPolicy: Qt.NoFocus
                        visible: root.term?.collapsed ?? false
                        icon.name: MementoSettings.interfaceSystemIcons ? "go-up" : null
                        icon.source: Utils.toImageProvider("arrow-drop-up", MementoPalette.text)
                        onClicked: if (root.term) root.term.collapsed = false
                    }
                }

                SelectableLabel {
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignLeft
                    wrapMode: TextEdit.WordWrap
                    visible: text.length > 0

                    font.family: MementoSettings.interfaceSearchConjFont.family
                    font.italic: MementoSettings.interfaceSearchConjFont.italic
                    font.underline: MementoSettings.interfaceSearchConjFont.underline
                    font.pointSize: MementoSettings.interfaceSearchConjFont.pointSize
                    font.weight: MementoSettings.interfaceSearchConjFont.weight
                    font.overline: MementoSettings.interfaceSearchConjFont.overline
                    font.strikeout: MementoSettings.interfaceSearchConjFont.strikeout
                    font.letterSpacing: MementoSettings.interfaceSearchConjFont.letterSpacing
                    font.wordSpacing: MementoSettings.interfaceSearchConjFont.wordSpacing
                    font.kerning: MementoSettings.interfaceSearchConjFont.kerning
                    font.preferShaping: MementoSettings.interfaceSearchConjFont.preferShaping
                    font.hintingPreference: MementoSettings.interfaceSearchConjFont.hintingPreference
                    font.styleName: MementoSettings.interfaceSearchConjFont.styleName
                    color: MementoPalette.accent

                    text: root.term?.conjugationExplanation ?? ""
                }
            }
        }

        CenteredFlow {
            id: tagsLayout
            Layout.fillWidth: true
            spacing: 5
            visible: !root.term?.collapsed && (root.term?.tags.length ?? false)

            Repeater {
                model: root.term?.tags ?? []
                delegate: TagLabel {
                    required property int index
                    tag: root.term?.tags[index]
                }
            }
        }

        CenteredFlow {
            id: frequencyLayout
            Layout.fillWidth: true
            spacing: 5
            visible: !root.term?.collapsed && frequencyRepeater.count > 0

            Repeater {
                id: frequencyRepeater
                model: Utils.foldFrequencies(root.term?.frequencies)
                delegate: FrequencyLabel {
                    name: modelData.name
                    value: modelData.value
                }
            }
        }

        CenteredFlow {
            id: pitchLayout
            Layout.fillWidth: true
            spacing: 5
            visible: !root.term?.collapsed && (root.term?.pitches.length ?? false)

            Repeater {
                model: root.term?.pitches ?? []
                delegate: TermPitch {
                    required property int index
                    pitch: root.term?.pitches[index]
                }
            }
        }

        Repeater {
            id: glossaryRepeater
            Layout.fillWidth: true

            model: root.term?.definitions ?? []
            delegate: TermGlossary {
                required property int index
                term: root.term
                definition: root.term?.definitions[index]
                canvasColor: root.canvasColor
                visible: !root.term?.collapsed

                onSearchRequested: (query) => root.searchRequested(query)
            }
        }
    }
}
