// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic

// One pack of the library: what it is, what made it, where it is, and what can be done with it.
Column {
    id: details

    property var pack: null
    property bool back: false   // its own view at the smallest size: a way back to the list
    readonly property var p: pack || ({})
    readonly property bool gone: p.state === "missing"
    readonly property bool free: backend.library.busy === "" && backend.state !== "building" && backend.busy === ""

    signal backWanted()
    signal exportWanted()
    signal removeWanted()
    signal againWanted()
    signal kitWanted(string app)

    spacing: 12

    Push { visible: details.back; text: "All packs"; kind: "soft"; pic: "library"; onClicked: details.backWanted() }

    Card {
        width: parent.width
        spacing: 14
        Row {
            width: parent.width
            spacing: 18
            Cover { id: art; width: 96; height: 96; picture: details.p.cover || ""; name: details.p.name || "" }
            Column {
                width: parent.width - art.width - 18
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Words { width: parent.width; text: details.p.name || ""; style: "name"; Accessible.role: Accessible.Heading }
                Words { width: parent.width; visible: text !== ""; text: details.p.version ? "Version " + details.p.version : ""; style: "small" }
                Chip { text: details.p.state === "kit" ? "New kit" : details.p.state === "old" ? "Out of date" : details.gone ? "Missing" : "Ready"; warn: details.p.state !== "ready" }
            }
        }
        Notice {
            width: parent.width
            visible: details.p.state === "old" || details.p.state === "kit" || details.gone
            bad: details.gone
            title: details.gone ? "The pack is gone" : details.p.why || ""
            advice: details.gone ? "It was moved or deleted outside the builder. Build it again, or remove it from the library."
                 : details.p.state === "kit" ? "Build it again to use it. The game runs as it is."
                                 : "Build it again to bring it up to date."
        }
    }

    Card {
        width: parent.width
        pad: 6
        Setting { live: false; pic: "build"; title: "Built with"; value: details.builtWith() }
        Setting {
            live: false
            pic: "layers"
            title: "Build kit"
            value: details.p.kit ? "Kit " + details.p.kit : "Not known, it was built before builder 1.4.8"
            visible: details.p.before !== true
            trailing: Push { text: "Versions"; kind: "soft"; implicitHeight: 38; Accessible.name: "Versions of the build kit of " + (details.p.name || ""); onClicked: details.kitWanted(details.p.app) }
        }
        Setting { live: false; pic: "update"; title: "Update and DLC"; value: details.updateWords() }
        Setting { live: false; pic: "play"; title: "Built"; value: (details.p.when || "Unknown") + (details.p.took ? ", it took " + details.p.took : "") }
        Setting { live: false; pic: "storage"; title: "Size on disk"; value: details.sizeWords() }
        Setting { live: false; pic: "folder"; title: "Where it is"; value: (details.p.pack || "").replace(/\\/g, "\\​") }  // a long path breaks at its folders
        Setting {
            live: false
            pic: "share"
            title: "Phone"
            value: details.phoneWords()
            warn: backend.devices.state === "done" && !backend.devices.list.some(d => d.ready)
            trailing: Row {
                spacing: 4
                Choice {
                    visible: backend.devices.list.length > 1
                    title: "Phone"
                    choices: [{ "key": "", "label": "The one connected" }].concat(backend.devices.list.map(d => ({ "key": d.serial, "label": d.name })))
                    picked: backend.options.serial
                    onPick: key => backend.setOption("serial", key)
                }
            }
        }
    }

    Flow {
        width: parent.width
        spacing: 10
        Push {
            text: backend.library.busy === "copy" ? "Copying" : "Copy to the phone"
            kind: "primary"
            pic: "share"
            enabled: details.free && !details.gone && backend.devices.list.some(d => d.ready)
            onClicked: backend.library.copyToPhone(details.p.id)
        }
        Push { text: backend.library.busy === "export" ? "Exporting" : "Export"; pic: "download"; enabled: details.free && !details.gone; onClicked: details.exportWanted() }
        Push { text: "Show in folder"; pic: "folder"; enabled: !details.gone; onClicked: backend.library.showFolder(details.p.id) }
        Item {
            width: buildAgainBtn.implicitWidth
            height: buildAgainBtn.implicitHeight
            HoverHandler { id: buildAgainTip }
            ToolTip.visible: !buildAgainBtn.enabled && buildAgainBtn.tip !== "" && buildAgainTip.hovered
            ToolTip.delay: 600
            ToolTip.text: buildAgainBtn.tip
            Push {
                id: buildAgainBtn
                text: "Build again"
                pic: "build"
                enabled: backend.state !== "building" && backend.state !== "reading" && backend.busy === ""
                tip: enabled ? "" : "A build runs. Build it again when that one is done."
                onClicked: details.againWanted()
            }
        }
        Push { text: "Remove"; kind: "danger"; enabled: details.free && !backend.upNext.isRunning; onClicked: details.removeWanted() }
    }

    Column {
        visible: backend.library.busy === "export"
        width: parent.width
        spacing: 8
        Strip {
            width: parent.width
            counted: false
        }
        Words {
            width: parent.width
            style: "small"
            text: "Exporting pack"
        }
    }

    Column {
        visible: backend.library.busy === "copy"
        width: parent.width
        spacing: 8
        Strip {
            width: parent.width
            counted: (backend.library.copying.total || 0) > 0
            fraction: counted ? backend.library.copying.done / backend.library.copying.total : 0
        }
        Row {
            width: parent.width
            spacing: 10
            Words {
                width: parent.width - stopCopyBtn.width - 10
                anchors.verticalCenter: parent.verticalCenter
                style: "small"
                text: backend.library.copying.words || ""
            }
            Push {
                id: stopCopyBtn
                text: "Stop"
                kind: "quiet"
                implicitHeight: 32
                onClicked: backend.library.stopCopy()
            }
        }
    }

    function sizeWords() {
        if (details.gone)
            return p.gameSize ? "Pack is gone, " + p.gameSize + " game" : "Nothing, the pack is gone"
        if (!p.size)
            return "Working it out"
        return p.gameSize ? p.size + " pack, " + p.gameSize + " game" : p.size + " pack"
    }
    function builtWith() {
        if (p.before)
            return "Built before the library"
        const builder = p.builder ? "Peanuts Native Builder " + p.builder : "Peanuts Native Builder"
        return p.peanuts ? builder + " for Peanuts Native " + p.peanuts : builder
    }
    function updateWords() {
        return (p.version ? "Update " + p.version : "The base game") + ", " + (p.dlc ? p.dlc + " DLC" : "no DLC")
    }
    function phoneWords() {
        const found = backend.devices.list, ready = found.filter(d => d.ready)
        if (backend.devices.state === "looking")
            return "Looking for phones"
        if (ready.length > 0) {
            const picked = found.find(d => d.serial === backend.options.serial)
            return picked ? picked.name : ready.length === 1 ? ready[0].name : ready.length + " phones are connected. Pick one."
        }
        if (found.length > 0)
            return "Allow USB debugging on the phone, then look again."
        return backend.devices.state === "done" ? "No phone found. Turn on USB debugging and plug it in." : ""
    }
}
