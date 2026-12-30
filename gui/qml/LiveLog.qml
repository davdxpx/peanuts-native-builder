// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs

// The device's live log for testers (Settings › Devices › Show the device's live log): what the app and the game write, as it comes.
Card {
    id: card

    property string name: ""
    readonly property var follows: backend.reports.liveState

    pad: 6

    Setting {
        live: false
        pic: "terminal"
        title: "Live log"
        value: card.follows.paused ? "Paused. New lines wait until you go on."
             : card.follows.following ? "What Peanuts Native and its game write on the " + card.name + ", as it comes."
             : "Not following. Plug the device in again."
    }
    Flow {
        x: 10
        width: parent.width - 20
        bottomPadding: 4
        spacing: 6
        Push { text: card.follows.paused ? "Go on" : "Pause"; kind: "soft"; pic: card.follows.paused ? "play" : "stop"; implicitHeight: 38; onClicked: backend.reports.pauseLive(!card.follows.paused) }
        Push { text: "Clear"; kind: "soft"; implicitHeight: 38; onClicked: backend.reports.clearLive() }
        Push { text: "Save"; kind: "soft"; pic: "download"; implicitHeight: 38; enabled: backend.reports.live.count > 0; onClicked: saveAs.open() }
    }
    Rectangle {
        width: parent.width
        height: 320
        radius: 14
        color: Look.bg

        Words {
            visible: lines.count === 0
            anchors.centerIn: parent
            width: parent.width - 40
            horizontalAlignment: Text.AlignHCenter
            style: "small"
            text: "Lines show up here as the app writes them. Start a game on the device to see the game's own."
        }
        ListView {
            id: lines
            property bool follow: true

            anchors.fill: parent
            anchors.margins: 12
            clip: true
            model: backend.reports.live
            acceptedButtons: Qt.NoButton
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            ScrollBar.vertical: Scroller {}
            onMovementEnded: follow = atYEnd
            onCountChanged: if (follow) Qt.callLater(positionViewAtEnd)
            WheelHandler { onWheel: event => { lines.follow = event.angleDelta.y < 0 && lines.contentY + lines.height >= lines.contentHeight - 60; event.accepted = false } }

            delegate: Text {
                required property string line
                required property string tone
                width: lines.width - 10
                text: line
                textFormat: Text.PlainText
                wrapMode: Text.WrapAnywhere
                font.family: Look.mono
                font.pixelSize: 12
                lineHeight: 1.2
                color: tone === "bad" ? Look.danger : tone === "warn" ? Look.accent : Look.text
            }
        }
    }

    FileDialog {
        id: saveAs
        title: "Save the live log"
        fileMode: FileDialog.SaveFile
        defaultSuffix: "txt"
        nameFilters: ["Text (*.txt)", "All files (*)"]
        onAccepted: backend.reports.saveLive(selectedFile)
    }
}
