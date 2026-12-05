import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Ripose.Memento

Window {
    id: root

    width: 1040
    height: 760
    color: MementoPalette.window
    title: qsTr("Player Options — Kyomi Player")

    RowLayout {
        anchors.fill: parent
        spacing: 0

        SideBarList {
            id: sidebar
            Layout.fillHeight: true
            Layout.preferredHeight: root.height

            model: ListModel {
                ListElement {
                    text: qsTr("Dictionary")
                    icon: "dictionary"
                    pageIndex: 0
                }
                ListElement {
                    text: qsTr("Search & Subtitles")
                    icon: "search"
                    pageIndex: 1
                }
                ListElement {
                    text: qsTr("Interface")
                    icon: "window"
                    pageIndex: 2
                }
                ListElement {
                    text: qsTr("Behavior")
                    icon: "gear"
                    pageIndex: 3
                }
                ListElement {
                    text: qsTr("Audio Sources")
                    icon: "volume-on"
                    pageIndex: 4
                }
                ListElement {
                    text: qsTr("Keybinds")
                    icon: "keyboard"
                    pageIndex: 5
                }
                ListElement {
                    text: qsTr("Application")
                    icon: "settings"
                    pageIndex: 6
                }
            }
        }

        Rectangle {
            Layout.fillHeight: true
            width: 1
            color: MementoPalette.border
        }

        StackLayout {
            id: stackLayoutPanels
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: {
                if (sidebar.currentIndex < 0 || sidebar.currentIndex >= sidebar.model.count)
                {
                    return 0;
                }
                return sidebar.model.get(sidebar.currentIndex).pageIndex;
            }

            DictionaryPage { }

            SearchPage { }

            InterfacePage { }

            BehaviorPage { }

            AudioSourcesPage { }

            KeybindsPage { }

            ApplicationPage { }
        }
    }
}
