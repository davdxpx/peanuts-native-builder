// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs

// The games Peanuts Native builds (the signed peanuts-kits feed), each with its build kit; the picked one's versions beside the table
// or on their own at the smallest size, and the downloads with their bars.
AppPage {
    id: page

    signal againWanted(string pack)     // Build again of a pack
    signal libraryWanted(string pack)   // a pack in the Library

    readonly property var profiles: backend.profiles
    readonly property var kits: backend.kits
    readonly property var work: kits.work
    readonly property var items: work.items || ({})
    readonly property bool looking: profiles.state === "updating"
    readonly property bool free: !looking && backend.state !== "building"   // kits stay as they are while one is built with
    readonly property bool wide: usable >= 980
    property string shows: "All games"
    property string picked: ""
    readonly property var updates: profiles.games.filter(g => g.update && !items[g.app])
    readonly property var found: {
        const word = find.text.trim().toLowerCase()
        const some = shows === "My games" ? profiles.games.filter(g => g.mine) : shows === "All games" ? profiles.games : profiles.games.filter(g => g.update || items[g.app])
        return word ? some.filter(g => (g.name + " " + g.app).toLowerCase().includes(word)) : some
    }
    readonly property var chosen: profiles.games.find(g => g.app === picked) || (wide ? found.find(g => g.mine) || found[0] || null : null)
    readonly property bool alone: !wide && chosen !== null

    onAloneChanged: flick.contentY = 0

    // ---- Find, which games, and where kits come from ----
    Item {
        width: parent.width
        height: page.wide ? 48 : 108
        visible: !page.alone
        Rectangle {
            id: finder
            anchors.left: parent.left
            anchors.right: page.wide ? which.left : parent.right
            anchors.rightMargin: page.wide ? 12 : 0
            height: 48
            radius: Look.buttonRadius
            color: Look.tint
            border.color: find.activeFocus ? Look.accent : Look.cardStroke
            border.width: find.activeFocus ? 2.5 : 1

            Pic { id: lens; x: 15; name: "search"; size: 21; anchors.verticalCenter: parent.verticalCenter }
            TextField {
                id: find
                anchors.left: lens.right
                anchors.right: clear.visible ? clear.left : parent.right
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                leftPadding: 12
                rightPadding: clear.visible ? 4 : 14
                placeholderText: "Find a game by name or title ID"
                placeholderTextColor: Look.text2
                color: Look.text
                selectionColor: Look.banana
                selectedTextColor: Look.bananaInk
                font.family: Look.sans
                font.pixelSize: 15
                background: null
                Accessible.name: "Find a game"
                Keys.onEscapePressed: text = ""
            }
            Tap {
                id: clear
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
            id: which
            readonly property string updatesWord: page.updates.length > 0 ? "Updates " + page.updates.length : "Updates"
            anchors.right: buttons.left
            anchors.rightMargin: 12
            y: page.wide ? 0 : 60
            width: page.wide ? 350 : parent.width - buttons.width - 12
            height: 48
            choices: ["All games", "My games", updatesWord]
            picked: page.shows === "Updates" ? updatesWord : page.shows
            onPick: choice => page.shows = choice === updatesWord ? "Updates" : choice
        }
        Row {
            id: buttons
            anchors.right: parent.right
            y: page.wide ? 0 : 60
            spacing: 12
            Push {
                height: 48
                text: "Look for updates"
                pic: "update"
                enabled: page.free
                onClicked: backend.updateProfiles()
            }
            Push { height: 48; text: "Import kits"; pic: "folder"; enabled: page.free; onClicked: picker.open() }
        }
    }
    Shortcut { sequences: [StandardKey.Find]; enabled: page.shown && !page.alone; onActivated: if (!window.hasModal()) find.forceActiveFocus() }

    Strip { width: parent.width; visible: page.looking; counted: false }
    // no list on this PC yet: the question is asked here, nothing is fetched before the answer
    Notice {
        width: parent.width
        visible: page.profiles.missing === true && !page.looking && page.profiles.message === ""
        bad: false
        title: page.kits.allowed ? "Get the list of games" : "Allow kit downloads to see the games"
        advice: "The games Peanuts Native builds and their signed build kits come from peanuts-kits on GitHub. The packer and a game's kit are fetched when you build it. Nothing is fetched before you allow it."
        Push {
            text: page.kits.allowed ? "Get the list" : "Allow kit downloads"
            kind: "primary"
            pic: "download"
            enabled: backend.state !== "building"
            onClicked: {
                if (!page.kits.allowed)
                    page.kits.allow(true)
                backend.updateProfiles()
            }
        }
    }
    Notice {
        width: parent.width
        visible: page.profiles.message !== ""
        title: page.profiles.state === "failed" ? "The look for new kits did not finish" : page.profiles.message
        advice: page.profiles.state === "failed" ? page.profiles.message : ""
        bad: page.profiles.state === "failed"
        Push { visible: page.profiles.state === "failed"; text: "Try again"; kind: "soft"; pic: "update"; enabled: page.free; onClicked: backend.updateProfiles() }
        Push { visible: page.profiles.state === "release"; text: "Open releases"; kind: "soft"; pic: "external"; onClicked: backend.open("releases") }
    }
    KitDownloads { width: parent.width }
    Notice {
        width: parent.width
        visible: page.updates.length > 0 && !page.work.busy && !page.alone
        bad: false
        title: page.updates.length === 1 ? "1 build kit has an update" : page.updates.length + " build kits have an update"
        advice: page.names(page.updates) + ". Your packs keep running as they are until you build them again."
        Push { text: "Update all"; kind: "primary"; pic: "download"; enabled: page.free; onClicked: page.kits.updateAll() }
    }

    Split {
        id: split
        share: 0.6
        visible: page.profiles.games.length > 0

        // ---- The table ----
        Card {
            id: table
            readonly property real kitX: width - 12 - 240
            readonly property bool tried: page.profiles.games.some(g => g.tests.words !== undefined) && width >= 680   // the feed says how far kits were tried
            readonly property bool roomy: width >= (tried ? 860 : 620)
            readonly property real triedX: tried ? kitX - 160 : kitX
            readonly property real versionsX: roomy ? triedX - 124 : triedX

            width: parent.width
            pad: 6
            visible: !page.alone && page.found.length > 0

            Item {   // the columns' names
                width: parent.width
                height: 40
                Words {
                    x: 61
                    width: Math.max(80, (table.roomy ? table.versionsX : table.tried ? table.triedX : table.kitX) - 61 - 12)
                    elide: Text.ElideRight
                    wrapMode: Text.NoWrap
                    anchors.verticalCenter: parent.verticalCenter
                    style: "section"
                    text: (page.found.length === page.profiles.games.length ? "" : page.found.length + " of ") + page.profiles.games.length + " games"
                }
                Words { x: table.versionsX; visible: table.roomy; text: "Versions"; style: "section"; anchors.verticalCenter: parent.verticalCenter }
                Words { x: table.triedX; visible: table.tried; text: "Tests"; style: "section"; anchors.verticalCenter: parent.verticalCenter }
                Words { x: table.kitX; text: "Build kit"; style: "section"; anchors.verticalCenter: parent.verticalCenter }
            }
            Rectangle { width: parent.width - 20; x: 10; height: 1; color: Look.cardStroke }

            ListView {
                id: list
                width: parent.width
                height: Math.min(contentHeight, Math.max(324, page.height - 190 - (page.work.busy ? 100 : page.updates.length > 0 ? 84 : 0)))
                clip: true
                model: page.found
                acceptedButtons: Qt.NoButton
                boundsBehavior: Flickable.StopAtBounds
                reuseItems: true
                ScrollBar.vertical: Scroller {}
                Keys.onUpPressed: {
                    if (page.found.length === 0) return
                    const idx = Math.max(0, page.found.findIndex(g => g.app === page.picked))
                    const next = Math.max(0, idx - 1)
                    page.picked = page.found[next].app
                    list.positionViewAtIndex(next, ListView.Contain)
                }
                Keys.onDownPressed: {
                    if (page.found.length === 0) return
                    const idx = page.found.findIndex(g => g.app === page.picked)
                    const next = Math.min(page.found.length - 1, idx + 1)
                    page.picked = page.found[next].app
                    list.positionViewAtIndex(next, ListView.Contain)
                }

                delegate: Tap {
                    id: row
                    required property var modelData
                    readonly property var item: page.items[modelData.app] || null
                    readonly property bool on: page.chosen !== null && page.chosen.app === modelData.app
                    width: list.width
                    implicitHeight: 54
                    radius: 12
                    edge: on && page.wide ? Look.accent : "transparent"
                    text: modelData.name + ", " + (item ? item.words : modelData.chip) + (modelData.tests.words ? ", " + modelData.tests.words : "")
                    onClicked: page.picked = modelData.app

                    contentItem: Item {
                        Cover { visible: row.modelData.cover !== ""; x: 10; width: 36; height: 36; anchors.verticalCenter: parent.verticalCenter; picture: row.modelData.cover; name: row.modelData.name }
                        Rectangle {
                            visible: row.modelData.cover === ""
                            x: 10
                            width: 36
                            height: 36
                            radius: 11
                            color: Look.tint
                            anchors.verticalCenter: parent.verticalCenter
                            Words { anchors.centerIn: parent; style: "label"; font.weight: Font.ExtraBold; color: Look.accent; text: row.modelData.name.charAt(0).toUpperCase(); Accessible.ignored: true }
                        }
                        Words {
                            x: 61
                            width: table.versionsX - 61 - 12
                            anchors.verticalCenter: parent.verticalCenter
                            style: "label"
                            text: row.modelData.name
                            wrapMode: Text.NoWrap
                            elide: Text.ElideRight
                            Accessible.ignored: true
                        }
                        Words {
                            x: table.versionsX
                            visible: table.roomy
                            width: 114
                            anchors.verticalCenter: parent.verticalCenter
                            style: "small"
                            color: Look.text
                            text: row.modelData.versions
                            wrapMode: Text.NoWrap
                            elide: Text.ElideRight
                            Accessible.ignored: true
                        }
                        Column {   // how far it was tried, and on what
                            x: table.triedX
                            visible: table.tried
                            width: 148
                            anchors.verticalCenter: parent.verticalCenter
                            Words { width: parent.width; style: "small"; font.weight: Font.DemiBold; color: Look.tone(row.modelData.tests.tone || ""); text: row.modelData.tests.word || ""; wrapMode: Text.NoWrap; elide: Text.ElideRight; Accessible.ignored: true }
                            Words { visible: text !== ""; width: parent.width; style: "small"; font.pixelSize: 12; text: row.modelData.tests.place || ""; wrapMode: Text.NoWrap; elide: Text.ElideRight; Accessible.ignored: true }
                        }
                        // its build kit: the bar while it is fetched, else its size and what can be done
                        Column {
                            visible: row.item !== null
                            x: table.kitX
                            width: 180
                            spacing: 6
                            anchors.verticalCenter: parent.verticalCenter
                            Strip { width: parent.width; fraction: row.item ? row.item.fraction : 0 }
                            Words { width: parent.width; style: "small"; text: row.item ? row.item.words : ""; wrapMode: Text.NoWrap }
                        }
                        Tap {
                            visible: row.item !== null
                            x: table.kitX + 190
                            anchors.verticalCenter: parent.verticalCenter
                            implicitWidth: 40
                            implicitHeight: 40
                            radius: 20
                            text: "Stop the download of " + row.modelData.name
                            onClicked: page.kits.stop(row.modelData.app)
                            contentItem: Item { Pic { anchors.centerIn: parent; name: "close"; size: 18; ink: Look.text2 } }
                        }
                        Row {
                            visible: row.item === null && row.modelData.state !== ""
                            x: table.kitX
                            spacing: 8
                            anchors.verticalCenter: parent.verticalCenter
                            Words { width: 56; style: "small"; text: row.modelData.size; wrapMode: Text.NoWrap; anchors.verticalCenter: parent.verticalCenter; Accessible.ignored: true }
                            Chip { visible: row.modelData.state === "here"; pic: "check"; text: "On this PC"; anchors.verticalCenter: parent.verticalCenter }
                            Chip { visible: row.modelData.state === "needs"; pic: "info"; text: row.modelData.needs; anchors.verticalCenter: parent.verticalCenter }
                            Chip { visible: row.modelData.state === "device"; pic: "companion"; warn: true; text: "Only on the device"; anchors.verticalCenter: parent.verticalCenter }
                            Push {
                                visible: row.modelData.state === "get" || row.modelData.state === "update"
                                text: row.modelData.state === "get" ? "Get kit" : "Update"
                                kind: row.modelData.state === "get" ? "soft" : "tonal"
                                pic: row.modelData.state === "get" ? "download" : "update"
                                implicitHeight: 38
                                enabled: page.free
                                Accessible.name: (row.modelData.state === "get" ? "Get the build kit of " : "Update the build kit of ") + row.modelData.name
                                onClicked: page.kits.get(row.modelData.app)
                            }
                        }
                    }
                }
            }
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
                text: find.text !== "" ? "No game matches. Look for updates to see the newest games."
                    : page.shows === "Updates" ? "Every kit is up to date." : "Games you built, have a kit of or have on a device show up here."
            }
            Push {
                visible: find.text !== ""
                anchors.horizontalCenter: parent.horizontalCenter
                text: "Clear search"
                kind: "soft"
                onClicked: { find.text = ""; find.forceActiveFocus() }
            }
        }
        Words {
            visible: !page.alone && page.profiles.asOf !== ""
            width: parent.width
            horizontalAlignment: Text.AlignRight
            rightPadding: 8
            style: "small"
            text: page.profiles.asOf
        }
        GameDetails {
            visible: page.alone
            width: parent.width
            game: page.alone ? page.chosen : null
            back: true
            free: page.free
            onBackWanted: page.picked = ""
            onTestsWanted: tests.show(page.chosen)
            onAgainWanted: pack => page.againWanted(pack)
            onLibraryWanted: pack => page.libraryWanted(pack)
        }

        side: [
            GameDetails {
                visible: page.wide && page.chosen !== null
                width: parent.width
                game: page.wide ? page.chosen : null
                free: page.free
                onTestsWanted: tests.show(page.chosen)
                onAgainWanted: pack => page.againWanted(pack)
                onLibraryWanted: pack => page.libraryWanted(pack)
            }
        ]
    }

    TestsSheet { id: tests }

    function names(games) {
        const some = games.slice(0, 4).map(g => g.name)
        return some.join(", ") + (games.length > 4 ? " and " + (games.length - 4) + " more" : "")
    }
    function show(app) {
        find.text = ""
        shows = "All games"
        picked = app
        Qt.callLater(() => list.positionViewAtIndex(Math.max(0, found.findIndex(g => g.app === app)), ListView.Center))
    }

    FileDialog {
        id: picker
        title: "Choose kit files"
        fileMode: FileDialog.OpenFiles
        nameFilters: ["Build kits (*.pnk)", "All files (*)"]
        onAccepted: page.kits.importKits(selectedFiles)
    }
}
