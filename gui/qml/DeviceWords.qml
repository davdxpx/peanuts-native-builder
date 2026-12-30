// Developed by @davdxpx
import QtQuick

// What a device's card and row say: its name, how it is connected, its app, its free space and its state.
Column {
    id: words

    property var card: ({})
    readonly property bool trouble: ["unauthorized", "noperm", "offline", "broken", "noapp", "lostapp", "oldapp", "game"].indexOf(card.state) >= 0

    spacing: 4

    Words { width: parent.width; text: words.card.name || ""; style: "label"; elide: Text.ElideRight; wrapMode: Text.NoWrap; Accessible.ignored: true }
    Words { width: parent.width; text: [words.card.seen, words.card.appWords].filter(t => t).join(" · "); style: "small"; elide: Text.ElideRight; wrapMode: Text.NoWrap; Accessible.ignored: true }
    Strip { width: parent.width; visible: (words.card.space || "") !== ""; fraction: words.card.used || 0; opacity: words.card.connected ? 1 : 0.5 }
    Words { width: parent.width; visible: text !== ""; text: words.card.space || ""; style: "small"; Accessible.ignored: true }
    Repeater {
        model: (words.card.storages || []).slice(1)
        Column {
            required property var modelData
            width: parent.width
            spacing: 2
            Strip { width: parent.width; fraction: modelData.used || 0; opacity: words.card.connected ? 1 : 0.5 }
            Words { width: parent.width; text: modelData.label + ": " + modelData.space; style: "small"; elide: Text.ElideRight; wrapMode: Text.NoWrap; Accessible.ignored: true }
        }
    }
    Row {
        width: parent.width
        spacing: 8
        Mark {
            size: 18
            anchors.verticalCenter: parent.verticalCenter
            state_: words.card.state === "looking" ? "now" : words.trouble ? (words.card.state === "game" ? "warn" : "bad") : words.card.connected ? "done" : "next"
        }
        Words {
            width: parent.width - 26
            text: words.card.line || ""
            style: "small"
            color: words.trouble && words.card.state !== "game" ? Look.danger : Look.text
            maximumLineCount: 2
            elide: Text.ElideRight
            anchors.verticalCenter: parent.verticalCenter
            Accessible.ignored: true
        }
    }
}
