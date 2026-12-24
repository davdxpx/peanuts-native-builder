// Developed by @davdxpx
import QtQuick

// One game of the Games page: its build kit's versions, what is new in them, and what can be done with the kit.
Column {
    id: details

    property var game: null
    property bool back: false   // its own view at the smallest size: a way back to the table
    property bool free: true    // nothing builds and no list is fetched
    readonly property var g: game || ({})
    readonly property var item: (backend.kits.work.items || {})[g.app] || null

    signal backWanted()
    signal againWanted(string pack)
    signal libraryWanted(string pack)
    signal testsWanted()

    spacing: 12

    Push { visible: details.back; text: "All games"; kind: "soft"; pic: "game"; onClicked: details.backWanted() }

    Card {
        width: parent.width
        spacing: 14
        Row {
            width: parent.width
            spacing: 18
            Cover { id: art; width: 96; height: 96; picture: details.g.cover || ""; name: details.g.name || "" }
            Column {
                width: parent.width - art.width - 18
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Words { width: parent.width; text: details.g.name || ""; style: "name"; Accessible.role: Accessible.Heading }
                Words { width: parent.width; text: details.g.app || ""; style: "small"; font.family: Look.mono; font.pixelSize: 12 }
                Chip { visible: details.item === null && text !== ""; text: details.g.chip || ""; warn: details.g.state === "device" }
            }
        }
        Item {
            visible: details.item !== null
            width: parent.width
            implicitHeight: Math.max(bar.implicitHeight, stop.implicitHeight)
            Column {
                id: bar
                anchors.left: parent.left
                anchors.right: stop.left
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8
                Strip { width: parent.width; fraction: details.item ? details.item.fraction : 0 }
                Words { width: parent.width; style: "small"; text: details.item ? details.item.words : "" }
            }
            Push { id: stop; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; text: "Stop"; kind: "quiet"; implicitHeight: 38; onClicked: backend.kits.stop(details.g.app) }
        }
        Notice {
            width: parent.width
            visible: (details.g.note || "") !== ""
            bad: false
            title: details.g.note || ""
            advice: details.g.advice || ""
        }
    }

    Section { text: "Build kit"; visible: versions.visible }
    Card {
        id: versions
        width: parent.width
        pad: 6
        visible: (details.g.kits || []).length > 0
        Repeater {
            model: details.g.kits || []
            Setting {
                id: one
                required property var modelData
                live: false
                pic: modelData.used ? "check" : "layers"
                title: modelData.name
                value: modelData.words
                trailing: Push {
                    visible: one.modelData.act !== "" && details.item === null
                    text: one.modelData.act
                    kind: "soft"
                    implicitHeight: 38
                    enabled: details.free
                    Accessible.name: one.modelData.act + ": " + one.modelData.name + " of " + (details.g.name || "")
                    onClicked: backend.kits.useVersion(details.g.app, one.modelData.sha, one.modelData.later)
                }
            }
        }
    }

    // ---- How far it was tried: on the devices the builder knows, and everywhere ----
    Section { text: "Tests"; visible: tests.visible }
    Card {
        id: tests
        readonly property var t: details.g.tests || ({})
        width: parent.width
        pad: 6
        visible: t.words !== undefined
        Repeater {
            model: tests.t.devices || []
            Setting {
                id: device
                required property var modelData
                live: false
                pic: "companion"
                title: modelData.name
                value: modelData.gpu
                text: title + ", " + value + ", " + modelData.words
                trailing: Words { style: "small"; font.weight: Font.DemiBold; color: Look.tone(device.modelData.tone); text: device.modelData.words; wrapMode: Text.NoWrap; anchors.verticalCenter: parent ? parent.verticalCenter : undefined; Accessible.ignored: true }
            }
        }
        Setting {
            visible: (tests.t.devices || []).length === 0
            live: false
            pic: "companion"
            title: tests.t.words || ""
            value: "On no device the builder knows"
        }
        Setting {
            pic: "layers"
            title: tests.t.count > 0 ? "All tests (" + tests.t.count + ")" : "Tests by game version"
            value: "Game version " + (tests.t.version || "") + ": " + (tests.t.means || "")
            chevron: true
            onChosen: details.testsWanted()
        }
    }

    Section { text: details.g.update ? "What is new" : "What changed"; visible: news.visible }
    Card {
        id: news
        width: parent.width
        pad: 6
        visible: (details.g.news || []).length > 0
        Repeater {
            model: details.g.news || []
            Setting {
                required property var modelData
                live: false
                pic: "info"
                title: modelData.text
                value: modelData.by
            }
        }
    }

    Flow {
        width: parent.width
        spacing: 10
        Push {
            visible: details.item === null && (details.g.state === "get" || details.g.state === "update")
            text: details.g.state === "get" ? "Get kit" : "Update kit"
            kind: "primary"
            pic: "download"
            enabled: details.free
            onClicked: backend.kits.get(details.g.app)
        }
        Push { visible: details.g.again === true; text: "Build again"; kind: "primary"; pic: "build"; enabled: details.free && backend.state !== "reading" && backend.busy === ""; onClicked: details.againWanted(details.g.pack) }
        Push { visible: (details.g.pack || "") !== ""; text: "Show in the Library"; pic: "library"; onClicked: details.libraryWanted(details.g.pack) }
        Push { visible: details.g.here === true && details.item === null; text: "Remove kit"; kind: "danger"; enabled: details.free; onClicked: backend.kits.remove(details.g.app) }
    }
}
