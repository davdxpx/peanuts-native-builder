// Developed by @davdxpx
import QtQuick

// A quiet notice on the Build page: a new builder is ready, its download, and what went wrong.
Card {
    id: notice

    readonly property var up: backend.updates
    readonly property string at: up.state
    readonly property string builder: up.release.builder || ""
    readonly property bool moving: at === "downloading" || at === "unpacking" || at === "starting"

    visible: up.shown
    pad: 16
    Accessible.role: Accessible.AlertMessage
    Accessible.name: heading.text + (detail.text ? ". " + detail.text : "")

    Item {
        width: parent.width
        implicitHeight: Math.max(tile.height, words.implicitHeight, end.implicitHeight)

        Rectangle {
            id: tile
            width: 42
            height: 42
            radius: 12
            color: notice.at === "failed" ? Look.dangerTint : Look.tint
            anchors.verticalCenter: parent.verticalCenter
            Pic { anchors.centerIn: parent; name: notice.moving ? "download" : notice.at === "failed" ? "warning" : "update"; size: 22; ink: notice.at === "failed" ? Look.danger : Look.text; kernel: notice.at === "failed" ? Look.danger : Look.accent }
        }
        Column {
            id: words
            anchors.left: tile.right
            anchors.leftMargin: 14
            anchors.right: end.left
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
            Words {
                id: heading
                width: parent.width
                style: "label"
                Accessible.ignored: true
                text: notice.at === "downloading" ? "Downloading builder " + notice.builder
                    : notice.at === "unpacking" ? "Getting builder " + notice.builder + " ready"
                    : notice.at === "starting" ? "Starting builder " + notice.builder
                    : notice.at === "failed" ? "Updating to builder " + notice.builder + " did not finish"
                    : "Builder " + notice.builder + " is ready, based on Peanuts Native " + (notice.up.release.peanuts || "")
            }
            Strip {
                visible: notice.moving
                width: Math.min(parent.width, 360)
                fraction: notice.up.progress.fraction
                counted: notice.at === "downloading" && notice.up.progress.words !== ""
            }
            Words {
                id: detail
                width: parent.width
                visible: text !== ""
                style: "small"
                Accessible.ignored: true
                color: notice.at === "failed" ? Look.danger : Look.text2
                text: notice.at === "downloading" ? notice.up.progress.words
                    : notice.at === "failed" ? notice.up.message
                    : notice.at === "waiting" ? "It updates as soon as the builds are done."
                    : notice.at === "unpacking" ? "Then the builder closes and opens again in its new version." : ""
            }
        }
        Row {
            id: end
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Push {
                visible: notice.at === "ready" || notice.at === "failed"
                kind: "primary"
                pic: "download"
                text: notice.at === "failed" ? "Try again" : notice.up.building ? "Update when the builds are done" : "Update"
                onClicked: notice.up.update()
            }
            Push { visible: !notice.moving; kind: "quiet"; text: "What is new"; onClicked: notice.up.whatsNew() }
            Push { visible: notice.at === "downloading" || notice.at === "waiting"; kind: "soft"; text: "Cancel"; onClicked: notice.up.cancel() }
            Push {
                visible: notice.at === "ready" || notice.at === "failed"
                kind: "quiet"
                pic: "close"
                tip: "Put away for this version"
                Accessible.name: tip
                onClicked: notice.up.dismiss()
            }
        }
    }
}
