import QtQuick
import QtQuick.Shapes
import Ripose.Memento

Item {
    id: root

    property string text: ""
    property font font
    property color color: "white"
    property color background: "transparent"
    property color stroke: "black"
    property real strokeSize: 1.0
    property int lineSpacing: 0
    property int cursorShape: Qt.IBeamCursor
    property real furiganaRatio: 0.4

    property int hoverIndex: -1
    property int selectionStart: -1
    property int selectionEnd: -1
    readonly property string selectedText: root.text.substring(
                                               root.selectionStart, root.selectionEnd)

    readonly property int margin: Math.ceil(root.strokeSize / 2.0)

    signal clicked()
    signal doubleClicked()
    signal middleClicked()

    /**
     * Selects text and sets selectionStart, selectionEnd, and selectedText.
     * @param start The starting index of the text to select (inclusive).
     * @param end The ending index of the text to select (exclusive).
     */
    function select(start, end) {
        end = Math.min(end, root.text.length);

        if (start >= end)
        {
            clearSelection();
            return;
        }
        else if (start < 0 || end < 0)
        {
            clearSelection();
            return;
        }
        else if (start > root.text.length || end > root.text.length)
        {
            clearSelection();
            return;
        }

        root.clearSelection();
        root.selectionStart = start;
        root.selectionEnd = end;
    }

    /**
     * Clears the currently selected text.
     */
    function clearSelection() {
        root.selectionStart = -1;
        root.selectionEnd = -1;
    }

    /**
     * Creates a JSON model for a given string where each \n is it's own object.
     * The model contains a text property that has the text in the line.
     * The offset property contains the offset into the original text the line appears.
     * @param text The text string to turn into a model.
     * @return the JSON model.
     */
    function makeTextModel(text) {
        const lines = text.split("\n");
        let offset = 0;
        let model = [];
        for (let i = 0; i < lines.length; ++i)
        {
            model.push({ "text": lines[i], "offset": offset, });
            offset += lines[i].length + 1;
        }
        return model;
    }

    /**
     * Find non-overlapping longest-first ranges in a subtitle line matching
     * KyomiBridge.trackedForms so tracked vocabulary gets a subtle #A78BFA
     * underline while watching.
     */
    function findTrackedRanges(lineText, trackedForms) {
        if (!lineText || !trackedForms || trackedForms.length === 0)
        {
            return [];
        }
        let sorted = [];
        for (let i = 0; i < trackedForms.length; ++i)
        {
            const f = trackedForms[i];
            if (f && f.length > 0)
            {
                sorted.push(f);
            }
        }
        if (sorted.length === 0)
        {
            return [];
        }
        sorted.sort(function(a, b) { return b.length - a.length; });

        let ranges = [];
        let pos = 0;
        while (pos < lineText.length)
        {
            let matchedLen = 0;
            for (let j = 0; j < sorted.length; ++j)
            {
                const form = sorted[j];
                if (pos + form.length <= lineText.length &&
                    lineText.indexOf(form, pos) === pos)
                {
                    matchedLen = form.length;
                    break;
                }
            }
            if (matchedLen > 0)
            {
                ranges.push({ "start": pos, "end": pos + matchedLen });
                pos += matchedLen;
            }
            else
            {
                ++pos;
            }
        }
        return ranges;
    }

    implicitWidth: content.width
    implicitHeight: content.height

    onTextChanged: {
        root.hoverIndex = -1;
        root.clearSelection();
    }

    Column {
        id: content

        anchors.centerIn: parent
        spacing: root.lineSpacing

        Repeater {
            id: shapeRepeater

            model: root.makeTextModel(root.text)
            delegate: Rectangle {
                id: delegateRect

                required property string text
                required property int offset

                readonly property int selectionStart: {
                    if (root.selectionStart < 0)
                    {
                        return -1;
                    }
                    const start = root.selectionStart - delegateRect.offset;
                    return Math.max(start, 0);
                }

                readonly property int selectionEnd: {
                    if (root.selectionEnd < 0)
                    {
                        return -1;
                    }
                    const end = root.selectionEnd - delegateRect.offset;
                    return Math.min(end, delegateRect.text.length);
                }

                anchors.horizontalCenter: parent.horizontalCenter
                height: {
                    let height = strokeShape.implicitHeight;
                    if (furiganaRepeater.count > 0)
                    {
                        height += strokeShape.implicitHeight * root.furiganaRatio;
                    }
                    return height;
                }
                width: strokeShape.implicitWidth
                color: root.background

                Repeater {
                    id: furiganaRepeater

                    model: {
                        if (!MementoSettings.searchSubtitleFurigana)
                        {
                            return [];
                        }

                        const pairs = FuriganaParser.parse(delegateRect.text);
                        let offset = 0;
                        let model = [];
                        for (const pair of pairs)
                        {
                            if (pair.reading)
                            {
                                model.push({
                                    "text": pair.reading,
                                    "offset": offset,
                                    "length": pair.surface.length
                                });
                            }
                            offset += pair.surface.length;
                        }
                        return model;
                    }

                    delegate: Item {
                        id: delegateFurigana

                        required property string text
                        required property int offset
                        required property int length

                        anchors.bottom: strokeShape.top

                        x: {
                            /* These bind this property to things it doesn't directly depend on */
                            textEdit.implicitWidth;
                            root.font.pixelSize;
                            return textEdit.x + textEdit.positionToRectangle(delegateFurigana.offset).x;
                        }

                        height: strokeShape.implicitHeight * root.furiganaRatio
                        width: {
                            let start = textEdit.positionToRectangle(delegateFurigana.offset).x;
                            let end = textEdit.implicitWidth;
                            if (delegateFurigana.offset + delegateFurigana.length < delegateRect.text.length)
                            {
                                end = textEdit.positionToRectangle(
                                            delegateFurigana.offset + delegateFurigana.length).x;
                            }
                            return end - start;
                        }

                        Item {
                            id: furiganaContainerItem

                            anchors.horizontalCenter: parent.horizontalCenter
                            anchors.bottom: parent.bottom

                            height: furiganaStrokeShape.implicitHeight
                            width: furiganaStrokeShape.implicitWidth

                            transformOrigin: Item.Bottom
                            scale: {
                                const widthRatio = delegateFurigana.width / furiganaStrokeShape.implicitWidth;
                                const heightRatio = delegateFurigana.height / furiganaStrokeShape.implicitHeight;
                                return Math.min(widthRatio, heightRatio, root.furiganaRatio);
                            }

                            Shape {
                                id: furiganaStrokeShape
                                anchors.horizontalCenter: parent.horizontalCenter
                                anchors.bottom: parent.bottom
                                antialiasing: true
                                layer.enabled: true
                                layer.samples: 8
                                layer.smooth: true

                                ShapePath {
                                    strokeWidth: root.strokeSize
                                    strokeColor: root.stroke
                                    fillColor: "transparent"
                                    fillRule: ShapePath.WindingFill
                                    joinStyle: ShapePath.RoundJoin
                                    capStyle: ShapePath.RoundCap

                                    PathText {
                                        x: root.margin
                                        y: root.margin
                                        font: root.font
                                        text: delegateFurigana.text
                                    }
                                }
                            }

                            Shape {
                                id: textFuriganaShape
                                anchors.centerIn: furiganaStrokeShape
                                antialiasing: true
                                layer.enabled: true
                                layer.samples: 8
                                layer.smooth: true

                                ShapePath {
                                    strokeWidth: 0
                                    fillColor: root.color
                                    fillRule: ShapePath.WindingFill
                                    joinStyle: ShapePath.RoundJoin
                                    capStyle: ShapePath.RoundCap

                                    PathText {
                                        font: root.font
                                        text: delegateFurigana.text
                                    }
                                }
                            }
                        }
                    }
                }

                Shape {
                    id: strokeShape
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.bottom: parent.bottom
                    antialiasing: true
                    layer.enabled: true
                    layer.samples: 8
                    layer.smooth: true

                    ShapePath {
                        strokeWidth: root.strokeSize
                        strokeColor: root.stroke
                        fillColor: "transparent"
                        fillRule: ShapePath.WindingFill
                        joinStyle: ShapePath.RoundJoin
                        capStyle: ShapePath.RoundCap

                        PathText {
                            id: strokePathText
                            x: root.margin
                            y: root.margin
                            font: root.font
                            text: delegateRect.text
                        }
                    }
                }

                Rectangle {
                    id: selectionRect

                    readonly property int maxVerticalPadding: 10

                    anchors.verticalCenter: textShape.verticalCenter
                    x: {
                        if (delegateRect.selectionStart < 0 ||
                                delegateRect.selectionStart > textEdit.length)
                        {
                            return 0;
                        }
                        const startRect = textEdit.positionToRectangle(delegateRect.selectionStart);
                        return startRect.x + root.margin;
                    }
                    height: textShape.height + Math.min(selectionRect.maxVerticalPadding, root.margin) * 2
                    width: {
                        if (delegateRect.selectionStart < 0 ||
                                delegateRect.selectionStart > textEdit.length ||
                                delegateRect.selectionEnd < 0 ||
                                delegateRect.selectionEnd > textEdit.length ||
                                delegateRect.selectionStart >= delegateRect.selectionEnd)
                        {
                            return 0;
                        }
                        const startRect = textEdit.positionToRectangle(delegateRect.selectionStart);
                        const endRect = textEdit.positionToRectangle(delegateRect.selectionEnd);
                        return endRect.x - startRect.x;
                    }
                    color: MementoPalette.highlight
                    radius: 4
                    visible: delegateRect.selectionStart < delegateRect.selectionEnd
                }

                /* Subtle Tokyo Night #A78BFA underline beneath tracked vocabulary */
                Repeater {
                    model: root.findTrackedRanges(delegateRect.text, KyomiBridge.trackedForms)
                    delegate: Rectangle {
                        required property var modelData
                        anchors.bottom: textShape.bottom
                        anchors.bottomMargin: -2
                        height: 2.5
                        radius: 1.25
                        color: MementoPalette.accent
                        opacity: 0.9
                        x: {
                            textEdit.implicitWidth;
                            root.font.pixelSize;
                            const s = Math.max(0, Math.min(modelData.start, textEdit.length));
                            return textEdit.positionToRectangle(s).x + root.margin;
                        }
                        width: {
                            textEdit.implicitWidth;
                            root.font.pixelSize;
                            const s = Math.max(0, Math.min(modelData.start, textEdit.length));
                            const e = Math.max(s, Math.min(modelData.end, textEdit.length));
                            const sr = textEdit.positionToRectangle(s);
                            const er = e < delegateRect.text.length ?
                                textEdit.positionToRectangle(e) :
                                { "x": textEdit.implicitWidth };
                            return Math.max(0, er.x - sr.x);
                        }
                    }
                }

                Shape {
                    id: textShape
                    anchors.centerIn: strokeShape
                    antialiasing: true
                    layer.enabled: true
                    layer.samples: 8
                    layer.smooth: true

                    ShapePath {
                        strokeWidth: 0
                        fillColor: root.color
                        fillRule: ShapePath.WindingFill
                        joinStyle: ShapePath.RoundJoin
                        capStyle: ShapePath.RoundCap

                        PathText {
                            id: textPathText
                            font: root.font
                            text: delegateRect.text
                        }
                    }
                }

                TextEdit {
                    id: textEdit

                    /**
                     * Returns the index into the root.text property for the
                     * given x-coordinate.
                     * @param x The x-coordinate in textEdit space.
                     * @return The index of the given coordinates in root.text.
                     */
                    function getCharacterIndexAt(x) {
                        const pos = textEdit.positionAt(x, 0);
                        const rect = textEdit.positionToRectangle(pos);
                        const actualIndex = (x < rect.x) ? pos - 1 : pos;
                        const lineIndex = Math.max(0, Math.min(textEdit.text.length - 1, actualIndex));
                        return lineIndex + delegateRect.offset;
                    }

                    x: root.margin
                    anchors.verticalCenter: textShape.verticalCenter
                    font: root.font
                    color: "transparent"
                    readOnly: true
                    selectByMouse: false
                    selectByKeyboard: false
                    selectionColor: MementoPalette.highlight
                    wrapMode: TextEdit.NoWrap
                    renderType: TextEdit.QtRendering
                    text: delegateRect.text
                }

                MouseArea {
                    anchors.fill: textShape
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.MiddleButton
                    cursorShape: root.cursorShape
                    onPositionChanged: function(mouse) {
                        let x = mouse.x;
                        if (x >= 0 && x < textEdit.width)
                        {
                            let index = textEdit.getCharacterIndexAt(x);
                            root.hoverIndex = index;
                        }
                    }
                    onClicked: function(event) {
                        if (event.button === Qt.LeftButton)
                        {
                            root.clicked();
                        }
                        else if (event.button === Qt.MiddleButton)
                        {
                            root.middleClicked();
                        }
                    }
                    onDoubleClicked: root.doubleClicked()
                    onExited: root.hoverIndex = -1
                }
            }
        }
    }
}
