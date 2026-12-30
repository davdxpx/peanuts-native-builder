// Developed by @davdxpx
import QtQuick
import PeanutsBuilder 1.0

// Devices, under the cards: the last session played on the device with its frame rate, and those before it. The reports are the app's
// own (Peanuts Native 0.2.3 on), fetched when the device connects and after a game.
Column {
    id: section

    property var card: null   // the device
    readonly property var all: card ? backend.reports.sessions[card.serial] || [] : []
    property string picked: ""   // one of those before it, "" the last
    property bool more: false
    readonly property var one: all.find(s => s.id === picked) || all[0] || null
    readonly property var rest: all.filter(s => one && s.id !== one.id)

    signal cardWanted(var session)
    signal reportWanted(var session)

    onCardChanged: { picked = ""; more = false }
    spacing: 12
    visible: all.length > 0

    Section { text: section.one && section.all[0].id === section.one.id ? "Last session on the " + (section.card ? section.card.name : "") : "Session on the " + (section.card ? section.card.name : "") }
    Card {
        width: parent.width
        spacing: 14
        Column {
            width: parent.width
            spacing: 10
            Item {
                width: parent.width
                implicitHeight: Math.max(46, words.implicitHeight)
                Cover { id: art; width: 46; height: 46; anchors.verticalCenter: parent.verticalCenter; picture: section.one ? section.one.cover : ""; name: section.one ? section.one.name : "" }
                Column {
                    id: words
                    anchors.left: art.right
                    anchors.leftMargin: 14
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 1
                    Words { width: parent.width; style: "label"; text: section.one ? section.one.name : ""; elide: Text.ElideRight; maximumLineCount: 1 }
                    Words { width: parent.width; style: "small"; text: section.one ? section.one.when + "  ·  played for " + section.one.played : "" }
                }
            }
            Flow {
                width: parent.width
                spacing: 8
                Push { text: "Session card"; pic: "share"; implicitHeight: 38; onClicked: section.cardWanted(section.one) }
                Push { text: "Report how it runs"; kind: "soft"; pic: "log"; implicitHeight: 38; onClicked: section.reportWanted(section.one) }
            }
        }
        Column {
            width: parent.width
            visible: section.one !== null && section.one.line.length > 1
            spacing: 2
            FpsLine {
                id: line
                width: parent.width
                height: 100
                values: section.one ? section.one.line : []
                dip: section.one ? section.one.dip : -1
                grid: Look.cardStroke
                words: Look.text2
                line: Look.dark ? Look.banana : Look.bananaDeep
                behind: Look.card
                family: Look.sans
                Accessible.role: Accessible.Graphic
                Accessible.name: "Frame rate over the session" + (section.one && section.one.dipWords ? ", lowest " + section.one.dipWords : "")
            }
            Item {
                width: parent.width - 26
                height: 18
                Words { style: "small"; font.pixelSize: 12; text: "Start" }
                Words { anchors.right: parent.right; style: "small"; font.pixelSize: 12; text: "End" }
                Words {
                    visible: text !== ""
                    x: !section.one ? 0 : Math.max(44, Math.min(parent.width - 36 - width, parent.width * section.one.dip / Math.max(1, section.one.line.length - 1) - width / 2))
                    style: "small"
                    font.pixelSize: 12
                    color: Look.danger
                    text: section.one ? section.one.dipWords : ""
                }
            }
        }
        Flow {
            width: parent.width
            spacing: 10
            Repeater {
                model: section.one ? [{ "value": section.one.average, "name": "fps on average" }].concat(section.one.numbers) : []
                Column {
                    required property var modelData
                    width: Math.max(96, (parent.width - 50) / 6)
                    Words { style: "name"; font.pixelSize: 20; text: modelData.value }
                    Words { style: "small"; text: modelData.name }
                }
            }
        }
        Words { width: parent.width; visible: text !== ""; style: "small"; text: section.one ? [section.one.how, section.one.app ? "Peanuts Native " + section.one.app : ""].filter(t => t).join("  ·  ") : "" }
    }

    Section { text: "Other sessions"; visible: section.rest.length > 0 }
    Card {
        width: parent.width
        pad: 6
        visible: section.rest.length > 0
        Repeater {
            model: section.more ? section.rest : section.rest.slice(0, 4)
            Tap {
                id: row
                required property var modelData
                width: parent.width
                implicitHeight: 60
                radius: 12
                text: modelData.name + ", " + modelData.words
                onClicked: section.picked = modelData.id
                contentItem: Item {
                    Cover { id: pic; x: 8; width: 46; height: 46; anchors.verticalCenter: parent.verticalCenter; picture: row.modelData.cover; name: row.modelData.name }
                    Column {
                        anchors.left: pic.right
                        anchors.leftMargin: 14
                        anchors.right: go.left
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 1
                        Words { width: parent.width; style: "label"; text: row.modelData.name; elide: Text.ElideRight; maximumLineCount: 1; Accessible.ignored: true }
                        Words { width: parent.width; style: "small"; text: row.modelData.words; Accessible.ignored: true }
                    }
                    Pic { id: go; anchors.right: parent.right; anchors.rightMargin: 10; anchors.verticalCenter: parent.verticalCenter; name: "chevron-right"; size: 18; ink: Look.text2 }
                }
            }
        }
        Push { visible: section.rest.length > 4; text: section.more ? "Show fewer" : "Show all " + section.rest.length; kind: "quiet"; onClicked: section.more = !section.more }
    }
}
