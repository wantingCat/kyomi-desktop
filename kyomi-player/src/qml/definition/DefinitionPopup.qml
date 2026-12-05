import QtQuick
import QtQuick.Controls
import Ripose.Memento

Popup {
    id: root

    readonly property DictionarySearch search: dictionarySearch

    readonly property int matchLength: {
        if (dictionarySearch.terms.length > 0)
        {
            return dictionarySearch.terms[0].clozeBody.length;
        }
        else if (dictionarySearch.kanji)
        {
            return 1;
        }
        return 0;
    }

    readonly property bool shouldOpen: dictionarySearch.terms.length > 0 || dictionarySearch.kanji

    width: MementoSettings.interfacePopupWidth
    height: MementoSettings.interfacePopupHeight
    padding: 0

    background: Rectangle {
        color: MementoPalette.window
        border.color: MementoPalette.border
        border.width: 1
        radius: 10
    }

    function clearResults() {
        definitionPage.resetStack();
        dictionarySearch.clearResults();
    }

    onShouldOpenChanged: root.shouldOpen ? root.open() : root.close()
    onClosed: root.clearResults()

    Item {
        anchors.fill: parent
        anchors.margins: 1

        DefinitionPage {
            id: definitionPage
            anchors.fill: parent
            search: dictionarySearch
            showToolbar: true
            onClosePressed: root.close()

            Connections {
                target: dictionarySearch
                function onTermsChanged() {
                    if (dictionarySearch.terms.length > 0)
                    {
                        const t = dictionarySearch.terms[0];
                        const sentence = (t.clozePrefix || "") + (t.clozeBody || "") + (t.clozeSuffix || "");
                        KyomiBridge.recordLookup(t, sentence, 0.0);
                    }
                }
            }
        }
    }

    DictionarySearch {
        id: dictionarySearch
    }
}
