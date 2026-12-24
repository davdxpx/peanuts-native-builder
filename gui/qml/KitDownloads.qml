// Developed by @davdxpx
import QtQuick

// The build kits and the packer that are fetched, one after another: how far they are, Stop, and what did not come with why.
Column {
    id: downloads

    readonly property var work: backend.kits.work

    spacing: 12
    visible: work.busy === true || (work.problem || "") !== ""

    Card {
        width: parent.width
        visible: downloads.work.busy === true
        pad: 16
        Item {
            width: parent.width
            implicitHeight: Math.max(tile.height, words.implicitHeight)
            Rectangle {
                id: tile
                width: 42
                height: 42
                radius: 12
                color: Look.tint
                anchors.verticalCenter: parent.verticalCenter
                Pic { anchors.centerIn: parent; name: "download"; size: 22; kernel: Look.accent }
            }
            Column {
                id: words
                anchors.left: tile.right
                anchors.leftMargin: 14
                anchors.right: stop.left
                anchors.rightMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Words { width: parent.width; style: "label"; text: downloads.work.title || "" }
                Strip { width: parent.width; fraction: downloads.work.fraction || 0; Accessible.name: downloads.work.title || "" }
                Words { width: parent.width; style: "small"; text: downloads.work.words || ""; wrapMode: Text.NoWrap; elide: Text.ElideRight }
            }
            Push { id: stop; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; text: "Stop"; kind: "soft"; onClicked: backend.kits.stop("") }
        }
    }
    Notice {
        width: parent.width
        visible: (downloads.work.problem || "") !== ""
        title: downloads.work.problem || ""
        advice: downloads.work.advice || ""
        Push { text: "Try again"; kind: "soft"; pic: "update"; enabled: backend.state !== "building"; onClicked: backend.kits.retry(true) }
        Push { kind: "quiet"; pic: "close"; tip: "Put away"; Accessible.name: tip; onClicked: backend.kits.retry(false) }
    }
}
