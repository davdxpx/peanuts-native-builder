// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window
import QtQuick.Dialogs

// Every pack the builder made: a grid of cards on a wide window, a list at its smallest; the picked one's details beside it or on their own.
AppPage {
    id: page

    signal buildWanted()   // to the Build page
    signal filesWanted()   // to the Build page, with the file picker open
    signal kitWanted(string app)   // a game's build kit, on the Games page

    readonly property var lib: backend.library
    readonly property bool wide: usable >= 980
    property string picked: ""
    property string sort: "Last built"
    readonly property var found: {
        const word = find.text.trim().toLowerCase()
        const some = word ? lib.packs.filter(p => p.name.toLowerCase().includes(word)) : lib.packs.slice()
        return sort === "Name" ? some.sort((a, b) => a.name.localeCompare(b.name)) : some.sort((a, b) => b.finished.localeCompare(a.finished))
    }
    // on a wide window the first pack is shown until another is picked
    readonly property var chosen: lib.packs.find(p => p.id === picked) || (wide ? found[0] || null : null)
    readonly property var newer: lib.packs.filter(p => p.state === "kit")   // a newer build kit is there
    property string putAway: ""   // the packs the notice of newer kits was closed for
    readonly property bool alone: !wide && chosen !== null   // the details on their own at the smallest size

    onShownChanged: if (shown) lib.refresh()
    onAloneChanged: flick.contentY = 0
    function show(pack) { find.text = ""; picked = pack }

    // ---- Nothing built yet ----
    Card {
        width: parent.width
        visible: page.lib.packs.length === 0
        radius: 24
        pad: 30
        Item {
            width: parent.width
            height: Math.max(empty.implicitHeight, page.height - 80 - 60)
            Column {
                id: empty
                width: parent.width
                anchors.centerIn: parent
                spacing: 8
                Nut { width: 128; height: 128; anchors.horizontalCenter: parent.horizontalCenter }
                Item { width: 1; height: 10 }
                Words { width: parent.width; horizontalAlignment: Text.AlignHCenter; text: "Packs you build show up here"; style: "title" }
                Words { width: parent.width; horizontalAlignment: Text.AlignHCenter; text: "Each one with the version it was built with, and a button to copy it to the phone or build it again."; color: Look.text2 }
                Item { width: 1; height: 14 }
                Push { text: "Build a game"; kind: "primary"; pic: "build"; big: true; anchors.horizontalCenter: parent.horizontalCenter; onClicked: page.buildWanted() }
            }
        }
    }

    // ---- Find and sort ----
    Item {
        width: parent.width
        height: 48
        visible: page.lib.packs.length > 0 && !page.alone
        Rectangle {
            anchors.left: parent.left
            anchors.right: order.left
            anchors.rightMargin: 12
            height: parent.height
            radius: Look.buttonRadius
            color: Look.tint
            border.color: find.activeFocus ? Look.accent : Look.cardStroke
            border.width: find.activeFocus ? 2.5 : 1
            Pic { id: lens; x: 15; name: "search"; size: 21; anchors.verticalCenter: parent.verticalCenter }
            TextField {
                id: find
                anchors.left: lens.right
                anchors.right: clearFind.visible ? clearFind.left : parent.right
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                leftPadding: 12
                rightPadding: clearFind.visible ? 4 : 14
                placeholderText: "Find a pack by name"
                placeholderTextColor: Look.text2
                color: Look.text
                selectionColor: Look.banana
                selectedTextColor: Look.bananaInk
                font.family: Look.sans
                font.pixelSize: 15
                background: null
                Accessible.name: "Find a pack"
                Keys.onEscapePressed: text = ""
            }
            Tap {
                id: clearFind
                visible: find.text !== ""
                anchors.right: parent.right
                anchors.rightMargin: 4
                anchors.verticalCenter: parent.verticalCenter
                implicitWidth: 40
                implicitHeight: 40
                radius: 11
                text: "Clear"
                onClicked: { find.text = ""; find.forceActiveFocus() }
                contentItem: Item { Pic { name: "close"; size: 18; anchors.centerIn: parent } }
            }
        }
        Segmented {
            id: order
            anchors.right: parent.right
            width: 260
            height: parent.height
            choices: ["Last built", "Name"]
            picked: page.sort
            onPick: choice => page.sort = choice
        }
    }
    Shortcut { sequences: [StandardKey.Find]; enabled: page.shown && !page.alone && page.lib.packs.length > 0; onActivated: if (!window.hasModal()) find.forceActiveFocus() }
    Strip { width: parent.width; visible: page.lib.busy !== ""; counted: false }
    Notice {
        id: newKits
        readonly property string key: page.newer.map(p => p.id).join()
        width: parent.width
        visible: page.newer.length > 0 && !page.alone && page.putAway !== key
        bad: false
        title: page.newer.length === 1 ? "1 pack has a newer build kit" : page.newer.length + " packs have a newer build kit"
        advice: page.newer.slice(0, 4).map(p => p.name).join(", ") + (page.newer.length > 4 ? " and " + (page.newer.length - 4) + " more" : "") + ". Nothing is built by itself."
        Push {
            text: page.newer.length === 1 ? "Build it again" : page.newer.length === 2 ? "Build both again" : "Build all again"
            kind: "primary"
            pic: "build"
            onClicked: { const ids = page.newer.map(p => p.id); page.putAway = newKits.key; page.lib.buildAll(ids); page.buildWanted() }
        }
        Push { text: "Not now"; kind: "soft"; onClicked: page.putAway = newKits.key }
    }

    Split {
        id: split
        visible: page.lib.packs.length > 0
        share: 0.6

        // ---- The grid (wide) ----
        Flow {
            id: grid
            readonly property int columns: Math.max(2, Math.floor((width + 12) / 212))
            readonly property real tile: (width - 12 * (columns - 1)) / columns
            width: parent.width
            spacing: 12
            visible: page.wide
            Repeater {
                model: page.wide ? page.found : []
                Tap {
                    id: card
                    required property var modelData
                    readonly property bool on: page.chosen !== null && page.chosen.id === modelData.id
                    width: grid.tile
                    implicitHeight: tileWords.implicitHeight + grid.tile - 6
                    radius: Look.cardRadius
                    fill: Look.card
                    edge: on ? Look.accent : Look.cardStroke
                    text: modelData.name + ", " + page.stateWord(modelData)
                    onClicked: page.picked = modelData.id
                    contentItem: Item {
                        Cover { id: art; x: 12; y: 12; width: card.width - 24; height: width; picture: card.modelData.cover; name: card.modelData.name }
                        Column {
                            id: tileWords
                            anchors.top: art.bottom
                            anchors.topMargin: 10
                            x: 14
                            width: card.width - 28
                            spacing: 4
                            Words { width: parent.width; text: card.modelData.name; style: "label"; maximumLineCount: 2; elide: Text.ElideRight; Accessible.ignored: true }
                            Words { width: parent.width; text: page.facts(card.modelData); style: "small"; wrapMode: Text.NoWrap; elide: Text.ElideRight; Accessible.ignored: true }
                            Item { width: 1; height: 2 }
                            Chip { text: page.stateWord(card.modelData); warn: card.modelData.state !== "ready" }
                            Item { width: 1; height: 8 }
                        }
                    }
                }
            }
        }

        // ---- The list (at the smallest size) ----
        Card {
            width: parent.width
            pad: 6
            visible: !page.wide && !page.alone && page.found.length > 0
            Repeater {
                model: !page.wide && !page.alone ? page.found : []
                Setting {
                    id: row
                    required property var modelData
                    implicitHeight: 72
                    title: modelData.name
                    value: page.facts(modelData)
                    chevron: true
                    onChosen: page.picked = modelData.id
                    Cover { parent: row.contentItem; x: 6; width: 48; height: 48; anchors.verticalCenter: parent.verticalCenter; picture: row.modelData.cover; name: row.modelData.name }
                    trailing: Chip { text: page.stateWord(row.modelData); warn: row.modelData.state !== "ready" }
                }
            }
        }

        LibraryDetails {
            visible: page.alone
            width: parent.width
            pack: page.alone ? page.chosen : null
            back: true
            onBackWanted: page.picked = ""
            onExportWanted: exportTo.open()
            onRemoveWanted: remove.ask()
            onAgainWanted: page.again(page.chosen.id)
            onKitWanted: app => page.kitWanted(app)
        }

        Column {
            visible: !page.alone && page.found.length === 0
            width: parent.width
            topPadding: 30
            spacing: 10
            Words {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                color: Look.text2
                text: "No pack matches."
            }
            Push {
                visible: find.text !== ""
                anchors.horizontalCenter: parent.horizontalCenter
                text: "Clear search"
                kind: "soft"
                onClicked: { find.text = ""; find.forceActiveFocus() }
            }
        }

        side: [
            LibraryDetails {
                visible: page.wide && page.chosen !== null
                width: parent.width
                pack: page.wide ? page.chosen : null
                onExportWanted: exportTo.open()
                onRemoveWanted: remove.ask()
                onAgainWanted: page.again(page.chosen.id)
            onKitWanted: app => page.kitWanted(app)
            }
        ]
    }

    function stateWord(p) {
        return p.state === "kit" ? "New kit" : p.state === "old" ? "Out of date" : p.state === "missing" ? "Missing" : "Ready"
    }
    function facts(p) {
        return [p.version, p.when].filter(t => t).join(" · ")
    }
    function again(id) {
        const gone = page.lib.buildAgain(id)
        if (gone.length > 0) {
            goneFiles.files = gone
            goneFiles.open()
        } else {
            page.buildWanted()
        }
    }

    FolderDialog { id: exportTo; title: "Choose a folder on the phone, an SD card or this PC"; onAccepted: page.lib.exportTo(page.chosen.id, selectedFolder) }

    // ---- The files it was built from are gone ----
    Popup {
        id: goneFiles
        property var files: []
        anchors.centerIn: Overlay.overlay
        width: 480
        padding: 24
        modal: true
        focus: true
        property Item returnFocus: null
        onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
        onClosed: if (returnFocus && returnFocus.visible && returnFocus.enabled) returnFocus.forceActiveFocus()
        Overlay.modal: Rectangle { color: "#8C000000" }
        background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
        contentItem: Column {
            spacing: 10
            Words { width: parent.width; text: "Some files it was built from are gone"; style: "heading" }
            Words { width: parent.width; text: "Choose them again to build it. Moved or deleted:"; color: Look.text2 }
            Flickable {
                width: parent.width
                height: Math.min(contentHeight, Math.max(160, (Overlay.overlay ? Overlay.overlay.height : 600) - 280))
                contentHeight: goneList.implicitHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: Scroller {}
                Column {
                    id: goneList
                    width: parent.width
                    spacing: 4
                    Repeater {
                        model: goneFiles.files
                        Words { required property string modelData; width: parent.width; text: modelData; style: "small"; color: Look.text; font.family: Look.mono; wrapMode: Text.WrapAnywhere }
                    }
                }
            }
            Row {
                topPadding: 10
                spacing: 10
                anchors.right: parent.right
                Push { text: "Cancel"; kind: "soft"; onClicked: goneFiles.close() }
                Push { id: chooseAgain; text: "Choose files"; kind: "primary"; pic: "game"; onClicked: { goneFiles.close(); page.filesWanted() } }
            }
        }
        onOpened: chooseAgain.forceActiveFocus()
    }

    // ---- Remove: from the library only, or with the pack; deleting asks twice ----
    Popup {
        id: remove
        property bool sure: false
        property var pack: null
        readonly property string size: pack && pack.size ? " (" + pack.size + ")" : ""
        function ask() { pack = page.chosen; sure = false; open() }
        anchors.centerIn: Overlay.overlay
        width: 500
        padding: 24
        modal: true
        focus: true
        property Item returnFocus: null
        onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
        onClosed: if (returnFocus && returnFocus.visible && returnFocus.enabled) returnFocus.forceActiveFocus()
        Overlay.modal: Rectangle { color: "#8C000000" }
        background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
        contentItem: Column {
            spacing: 10
            Words { width: parent.width; text: remove.sure ? "Delete the pack for good?" : "Remove " + (remove.pack ? remove.pack.name : ""); style: "heading" }
            Words {
                width: parent.width
                color: Look.text2
                text: remove.sure ? "The pack folder" + remove.size + " is deleted from this PC. The game files it was built from stay."
                                  : "Remove it from the library only, and the pack stays on disk. Or delete the pack too. The game files it was built from always stay."
            }
            Flow {
                width: parent.width
                topPadding: 10
                spacing: 10
                layoutDirection: Qt.RightToLeft
                Push { visible: !remove.sure; id: libraryOnly; text: "Remove from the library"; kind: "primary"; onClicked: { page.lib.remove(remove.pack.id, false); remove.close() } }
                Push { visible: !remove.sure && remove.pack !== null && remove.pack.state !== "missing"; text: "Remove and delete the pack" + remove.size; kind: "danger"; onClicked: { remove.sure = true; keep.forceActiveFocus() } }
                Push { visible: remove.sure; text: "Delete"; kind: "danger"; onClicked: { page.lib.remove(remove.pack.id, true); remove.close() } }
                Push { id: keep; text: "Cancel"; kind: "soft"; onClicked: remove.close() }
            }
        }
        onOpened: libraryOnly.forceActiveFocus()
    }
}
