import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Ripose.Memento

ColumnLayout {
    id: root

    required property Term term
    required property TermDefinition definition
    required property color canvasColor

    readonly property string selectedText: glossaryText.ankiSelectedText

    signal searchRequested(query: string)

    CenteredFlow {
        Layout.fillWidth: true
        spacing: 5

        Repeater {
            model: root.definition?.tags ?? []
            delegate: TagLabel {
                required property int index
                tag: root.definition?.tags[index]
            }
        }

        DictionaryLabel {
            info: root.definition?.dictionaryInfo
        }
    }

    GlossaryText {
        id: glossaryText
        Layout.fillWidth: true
        persistentSelection: true
        definition: root.definition
        canvasColor: root.canvasColor

        onSearchRequested: (query) => root.searchRequested(query)
    }
}
