import QtQuick
import QtQuick.Dialogs
import Ripose.Memento

Item {
    id: root

    signal filesSelected(var files)
    signal subtitleSelected(url file)

    function openVideo() {
        loadFileDialog.open();
    }

    function openSubtitle() {
        loadSubtitleDialog.open();
    }

    FileDialog {
        id: loadFileDialog
        currentFolder: Utils.getFileOpenDirectory(MementoSettings.behaviorFileOpenDirectory)
        fileMode: FileDialog.OpenFiles
        nameFilters: [
            qsTr("Video Files (%1)").arg("*.webm *.mkv *.vob *.ogv *.ogg *.avi *.mov *.qt *.mp4 *.m4p *.m4v *.mpg *.mp2 *.mpeg *.mpe *.mpv"),
            qsTr("All Files (*.*)")
        ]
        onAccepted: root.filesSelected(selectedFiles)
    }

    FileDialog {
        id: loadSubtitleDialog
        currentFolder: Utils.getFileOpenDirectory(MementoSettings.behaviorFileOpenDirectory)
        fileMode: FileDialog.OpenFile
        nameFilters: [
            qsTr("Subtitle Files (%1)").arg("*.ass *.idx *.lrc *.mks *.pgs *.rt *.scc *.smi *.srt *.ssa *.sub *.sup *.utf-8 *.utf *.utf8 *.vtt"),
            qsTr("All Files (*.*)")
        ]
        title: qsTr("Select Subtitle File")
        onAccepted: root.subtitleSelected(selectedFile)
    }
}
