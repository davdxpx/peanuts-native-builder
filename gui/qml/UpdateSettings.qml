// Developed by @davdxpx
import QtQuick

// Settings › Updates: the version, when the builder last looked, a button to look now and the switch to look on start.
Card {
    id: card

    readonly property var up: backend.updates

    pad: 6

    Setting {
        live: false
        pic: "update"
        title: "Version " + (backend.builderVersion || "unknown")
        warn: card.up.state === "" && card.up.message !== ""
        value: card.up.state === "checking" ? "Looking for updates"
            : card.up.state === "ready" || card.up.state === "waiting" ? "Builder " + (card.up.release.builder || "") + " is ready. Update it on the Build page."
            : card.up.message !== "" && card.up.state !== "failed" ? card.up.message
            : card.up.last
        trailing: Row {
            spacing: 10
            Mark {
                visible: card.up.state === "checking"
                size: 22
                state_: "now"
                anchors.verticalCenter: parent.verticalCenter
            }
            Push {
                text: "Look for updates"
                kind: "soft"
                implicitHeight: 38
                enabled: card.up.state !== "checking" && card.up.state !== "downloading" && card.up.state !== "unpacking" && card.up.state !== "starting"
                onClicked: card.up.check()
            }
        }
    }
    Toggle {
        pic: "search"
        title: "Look for updates on start"
        on: card.up.onStart
        onText: "At most once a day. Only GitHub is asked, and nothing is sent."
        offText: "Only when you look."
        onFlipped: to => card.up.setOnStart(to)
    }
}
