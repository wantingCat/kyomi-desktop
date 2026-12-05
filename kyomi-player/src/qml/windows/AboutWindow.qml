import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Ripose.Memento

Window {
    id: root
    title: qsTr("About Kyomi Player")
    height: rootLayout.implicitHeight + 24
    width: rootLayout.implicitWidth + 32
    color: MementoPalette.window

    ColumnLayout {
        id: rootLayout
        anchors.fill: parent
        anchors.margins: 16
        spacing: 6

        Label {
            Layout.alignment: Qt.AlignHCenter
            text: "Kyomi Player · 興味"
            font.pixelSize: 28
            font.bold: true
            color: MementoPalette.text
        }

        Label {
            Layout.alignment: Qt.AlignHCenter
            text: qsTr("Tokyo Night Immersion Fork (Memento %1)").arg(Features.version)
            color: MementoPalette.placeholderText
        }

        Label {
            Layout.alignment: Qt.AlignHCenter
            text: qsTr("GPLv2 (Based on Memento by Ripose)")
            color: MementoPalette.placeholderText
        }
    }
}
