// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// One game from its files to a pack: choose it, build it, take it to the device. The game on the left, what goes with it on the right.
AppPage {
    id: page

    readonly property string at: backend.state
    readonly property var game: backend.game
    readonly property bool empty: at === "empty" || at === "reading"
    readonly property bool checking: backend.busy === "check"
    readonly property bool forced: backend.options.anyVersion
    readonly property bool buildable: game.support === "ready" || game.support === "version" && forced
    readonly property var kit: backend.profiles.games.find(g => g.app === game.app) || null   // its row of the Games page
    readonly property bool queueing: backend.upNext.waiting > 0   // games wait: a new one goes on the list
    readonly property bool unsupported: game.support === "version" && !forced
    readonly property var found: backend.more.found || ({})   // an update the page found by itself
    readonly property bool rereading: backend.more.checking === true   // files read again on the card (Add update or DLC, a file removed)
    readonly property var readyDevices: (backend.devices.list || []).filter(d => d.ready)
    readonly property string copyLabel: {
        const picked = readyDevices.find(d => d.serial === backend.options.serial)
        if (picked) return "Copy to " + picked.name
        return readyDevices.length === 1 ? "Copy to " + readyDevices[0].name : "Copy to device"
    }

    signal filesWanted()
    signal folderWanted()
    signal keysWanted()
    signal outputWanted()
    signal exportWanted()
    signal storageWanted()
    signal kitWanted(string app)   // the game's build kit, on the Games page

    onAtChanged: flick.contentY = 0

    Shortcut { sequences: ["Ctrl+B"]; enabled: page.shown && page.at === "ready" && page.buildable && !page.checking && !page.queueing && !page.rereading; onActivated: if (!window.hasModal()) backend.build() }

    UpdateNotice { id: updateNotice; width: parent.width }
    MenuNotice { id: menuNotice; width: parent.width }
    WatchNotice { id: watchNotice; width: parent.width }

    Split {
        id: split
        share: 0.62

        // ---- No game yet ----
        Card {
            id: drop
            width: parent.width
            visible: page.empty
            radius: 24
            pad: 30
            border.color: dropHover.hovered && page.at === "empty" ? Look.accent : Look.cardStroke

            Item {
                width: parent.width
                // the whole height of the page: the place to drop a game is as large as it can be
                height: Math.max(welcome.implicitHeight, (split.wide ? split.rightHeight : 0) - 2 * drop.pad,
                                 page.height - 80 - 2 * drop.pad - (problem.visible ? problem.height + 12 : 0) - (upNext.visible ? upNext.height + 12 : 0)
                                 - (updateNotice.visible ? updateNotice.height + 12 : 0) - (menuNotice.visible ? menuNotice.height + 12 : 0)
                                 - (watchNotice.visible ? watchNotice.height + 12 : 0))
                HoverHandler { id: dropHover; cursorShape: page.at === "empty" ? Qt.PointingHandCursor : Qt.ArrowCursor }
                MouseArea {
                    anchors.fill: parent
                    enabled: page.at === "empty"
                    onClicked: page.filesWanted()
                }

                Column {
                    id: welcome
                    width: parent.width
                    anchors.centerIn: parent
                    spacing: 8

                    Nut {
                        width: 128
                        height: 128
                        anchors.horizontalCenter: parent.horizontalCenter
                        knocks: page.at === "reading"
                        open: page.at === "reading" ? 0.3 : 0
                    }
                    Item { width: 1; height: 8 }
                    Words {
                        anchors.horizontalCenter: parent.horizontalCenter
                        horizontalAlignment: Text.AlignHCenter
                        style: "name"
                        text: page.at === "reading" ? "Reading the game files" : "Drop your game here"
                    }
                    Words {
                        visible: page.at === "empty"
                        width: Math.min(parent.width, 470)
                        anchors.horizontalCenter: parent.horizontalCenter
                        horizontalAlignment: Text.AlignHCenter
                        style: "body"
                        color: Look.text2
                        text: "The base game with its update and DLC, a .nup, or a dump folder."
                    }
                    Item { width: 1; height: 8 }
                    Strip {
                        visible: page.at === "reading"
                        width: 300
                        counted: false
                        anchors.horizontalCenter: parent.horizontalCenter
                    }
                    Flow {
                        visible: page.at === "empty"
                        width: Math.min(parent.width, choose.implicitWidth + folderButton.implicitWidth + 12)
                        anchors.horizontalCenter: parent.horizontalCenter
                        spacing: 12
                        Push { id: choose; text: "Choose files"; kind: "primary"; pic: "game"; big: true; onClicked: page.filesWanted() }
                        Push { id: folderButton; text: "Choose folder"; pic: "folder"; big: true; onClicked: page.folderWanted() }
                    }
                    Words {
                        visible: page.at === "empty"
                        topPadding: 6
                        anchors.horizontalCenter: parent.horizontalCenter
                        style: "small"
                        text: ".nsp, .xci, .nsz, .xcz and .nup"
                    }
                }
            }
        }
        Notice {
            id: problem
            width: parent.width
            visible: page.at === "empty" && backend.problem.title !== undefined
            title: backend.problem.title || ""
            advice: backend.problem.advice || ""
            Push { visible: backend.problem.keys === true; text: "Choose prod.keys"; kind: "soft"; pic: "key"; onClicked: page.keysWanted() }
        }

        // ---- The game ----
        Card {
            id: hero
            objectName: "hero"
            width: parent.width
            visible: !page.empty
            radius: 24
            pad: 24

            Item {
                width: parent.width
                implicitHeight: Math.max(art.height, words.implicitHeight)

                Item {
                    id: art
                    readonly property int side: Math.min(212, Math.round(hero.width * 0.32))
                    width: side + 26
                    height: side + 18
                    Cover { width: art.side; height: art.side; picture: page.game.cover || ""; name: page.game.name || "" }
                    Nut {
                        visible: page.at !== "ready"
                        width: 100
                        height: 100
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        knocks: page.at === "building" && !backend.progress.stopping
                        open: page.at === "done" ? 1 : backend.progress.overall || 0
                    }
                }
                Column {
                    id: words
                    objectName: "heroWords"
                    anchors.left: art.right
                    anchors.leftMargin: 22
                    anchors.right: parent.right
                    // beside the cover while it is shorter, from the top once it is taller: the card grows with it
                    y: Math.max(0, (art.height - implicitHeight) / 2)
                    spacing: 12

                    Column {
                        width: parent.width - 48
                        spacing: 2
                        Words { width: parent.width; style: "name"; text: page.game.name || ""; maximumLineCount: 2; elide: Text.ElideRight; Accessible.role: Accessible.Heading }
                        Words { width: parent.width; style: "small"; text: page.game.publisher || ""; visible: text !== "" }
                    }

                    // Ready: what it is, and whether it can be built here
                    Flow {
                        visible: page.at === "ready"
                        width: parent.width
                        spacing: 8
                        Chip { visible: text !== ""; pic: "update"; text: page.version() }
                        Chip { visible: page.game.dlc > 0; pic: "layers"; text: page.game.dlc + " DLC" }
                        Chip { visible: page.game.need !== undefined; pic: "storage"; text: page.game.need || ""; warn: page.game.tight === true }
                        Chip { visible: page.game.checked === "good"; pic: "check"; text: "Files checked" }
                    }
                    Row {
                        visible: page.at === "ready" && !page.checking
                        width: parent.width
                        spacing: 12
                        Mark { id: mark; state_: page.buildable && !page.game.tight && page.game.checked !== "bad" ? "done" : page.game.support === "profile" || page.game.checked === "bad" ? "bad" : "warn" }
                        Column {
                            width: parent.width - mark.width - 12
                            spacing: 2
                            Words { width: parent.width; topPadding: 3; style: "label"; text: page.verdict()[0] }
                            Words { width: parent.width; style: "small"; text: page.verdict()[1]; visible: text !== "" }
                            Push { visible: page.game.tight === true; kind: "quiet"; pic: "storage"; text: "Free space in Tools › Storage"; onClicked: page.storageWanted() }
                            // Add update or DLC: what the picked files are, why some did not join, an update found by itself
                            Words { visible: page.rereading; width: parent.width; topPadding: 4; style: "small"; text: "Reading the game files" }
                            Strip { visible: page.rereading; width: parent.width; counted: false }
                            Repeater {
                                model: backend.more.refused || []
                                Words { required property var modelData; width: parent.width; style: "small"; color: Look.danger; text: modelData; wrapMode: Text.WrapAnywhere }
                            }
                            Column {
                                visible: page.found.file !== undefined
                                width: parent.width
                                topPadding: 6
                                spacing: 6
                                Words {
                                    width: parent.width
                                    style: "small"
                                    color: Look.text
                                    text: "Update " + (page.found.label || "") + " found " + (page.found.where || "") + ": " + (page.found.name || "")
                                    wrapMode: Text.WrapAnywhere
                                }
                                Push { text: "Add it"; kind: "primary"; pic: "add"; implicitHeight: 38; enabled: backend.busy === ""; onClicked: backend.addFound() }
                            }
                        }
                    }
                    Flow {
                        visible: page.at === "ready" && !page.checking && page.game.support !== "phone"
                        width: parent.width
                        topPadding: 4
                        spacing: 12
                        Push {
                            text: backend.options.dryRun ? "Dry run" : "Build"
                            kind: "primary"
                            pic: "build"
                            big: true
                            implicitWidth: 160
                            visible: page.buildable && !page.queueing
                            enabled: !page.rereading
                            tip: "Ctrl+B"
                            onClicked: backend.build()
                        }
                        Push {
                            visible: page.buildable
                            text: "Add to queue"
                            kind: page.queueing ? "primary" : "tonal"
                            pic: "add"
                            big: true
                            enabled: !page.rereading
                            onClicked: backend.upNext.addCurrent()
                        }
                        Push {
                            visible: page.game.kind === "files"
                            text: "Add update or DLC"
                            kind: page.found.file !== undefined ? "tonal" : page.unsupported ? "primary" : "quiet"
                            pic: "add"
                            big: true
                            enabled: backend.busy === "" && !page.rereading
                            onClicked: backend.moreWanted()
                        }
                        Push { visible: page.unsupported; text: "Build anyway"; big: true; pic: "build"; onClicked: backend.setOption("anyVersion", true) }
                        Push {
                            // no profile, or no kit index yet: the index is fetched (asked first while kit downloads are not allowed)
                            visible: page.game.support === "profile" || page.game.support === "kits" || page.game.support === "newer"
                            text: page.game.support !== "kits" ? "Look for updates" : backend.kits.allowed ? "Get the game list" : "Allow kit downloads"
                            kind: "primary"
                            pic: "download"
                            big: true
                            enabled: backend.profiles.state !== "updating" && !page.rereading
                            onClicked: backend.updateProfiles()
                        }
                        Push { visible: page.game.kind === "files" && page.buildable; enabled: !page.rereading; text: "Check files"; big: true; onClicked: backend.checkFiles() }
                    }
                    Strip { visible: page.at === "ready" && backend.profiles.state === "updating"; width: parent.width; counted: false }

                    // Building, or checking the files
                    Column {
                        visible: page.at === "building" || page.at === "ready" && page.checking
                        width: parent.width
                        spacing: 10
                        Item {
                            width: parent.width
                            height: step.height
                            Words { id: step; style: "label"; text: backend.progress.stopping ? "Stopping" : backend.progress.label || "" }
                            Words { anchors.right: parent.right; style: "label"; visible: page.at === "building"; text: (backend.progress.percent || 0) + " %" }
                        }
                        Strip {
                            width: parent.width
                            counted: page.at === "building" ? !backend.progress.stopping : backend.progress.counted === true
                            fraction: (page.at === "building" ? backend.progress.overall : backend.progress.fraction) || 0
                        }
                        Item {
                            width: parent.width
                            height: 20
                            Words { style: "small"; text: backend.progress.count || "" }
                            Words { anchors.right: parent.right; style: "small"; text: backend.progress.elapsed || "" }
                        }
                        Push {
                            text: "Stop"
                            kind: "danger"
                            pic: "stop"
                            enabled: !backend.progress.stopping
                            onClicked: backend.upNext.isRunning && backend.upNext.waiting > 0 ? stopChoice.open() : backend.stop()
                        }
                    }

                    // Done
                    Column {
                        visible: page.at === "done"
                        width: parent.width
                        spacing: 12
                        Row {
                            width: parent.width
                            spacing: 12
                            Mark { id: doneMark }
                            Column {
                                width: parent.width - doneMark.width - 12
                                spacing: 2
                                Words { width: parent.width; topPadding: 3; style: "label"; text: page.outcome()[0] }
                                Words { width: parent.width; style: "small"; text: page.outcome()[1]; wrapMode: Text.WrapAnywhere }
                            }
                        }
                        Strip { visible: backend.busy === "export"; width: parent.width; counted: false }
                        Flow {
                            visible: !backend.result.dryRun
                            width: parent.width
                            spacing: 12
                            Push {
                                visible: page.readyDevices.length > 0 && !backend.result.pushed
                                text: page.copyLabel
                                kind: "primary"
                                pic: "share"
                                big: true
                                enabled: backend.busy === "" && backend.result.ready === true && !backend.upNext.isRunning
                                onClicked: backend.copyToPhone()
                            }
                            Push {
                                text: "Export to folder"
                                kind: page.readyDevices.length > 0 && !backend.result.pushed ? "soft" : "primary"
                                pic: "download"
                                big: true
                                enabled: backend.busy === "" && backend.result.ready === true
                                onClicked: page.exportWanted()
                            }
                            Push { text: "Open folder"; pic: "folder"; big: true; enabled: backend.busy === "" && backend.result.ready === true; onClicked: backend.openOutput() }
                        }
                        Push { visible: backend.result.dryRun === true; text: "Build"; kind: "primary"; pic: "build"; big: true; onClicked: { backend.setOption("dryRun", false); backend.build() } }
                    }

                    // Stopped
                    Column {
                        visible: page.at === "failed"
                        width: parent.width
                        spacing: 12
                        Row {
                            width: parent.width
                            spacing: 12
                            Mark { id: badMark; state_: backend.problem.stopped ? "warn" : "bad" }
                            Column {
                                width: parent.width - badMark.width - 12
                                spacing: 2
                                Words { width: parent.width; topPadding: 3; style: "label"; text: backend.problem.title || "" }
                                Words { width: parent.width; style: "small"; text: backend.problem.advice || "" }
                                Push { visible: backend.problem.title === "There is not enough space"; kind: "quiet"; pic: "storage"; text: "Free space in Tools › Storage"; onClicked: page.storageWanted() }
                                Push { visible: backend.problem.title === "prod.keys is missing"; kind: "quiet"; pic: "key"; text: "Choose prod.keys"; onClicked: page.keysWanted() }
                                Push { visible: backend.problem.title === "The build kit does not fit this game"; kind: "quiet"; pic: "layers"; text: "Versions of the build kit"; onClicked: page.kitWanted(page.game.app) }
                            }
                        }
                        Flow {
                            width: parent.width
                            spacing: 12
                            Push { text: backend.problem.stopped ? "Go on" : "Try again"; kind: "primary"; pic: "build"; big: true; onClicked: { log.open = false; backend.build() } }
                            Push { text: log.open ? "Hide log" : "Show log"; pic: "log"; big: true; onClicked: log.open = !log.open }
                        }
                    }
                }
                // Another game: the chosen one is put aside
                Tap {
                    visible: page.at === "ready" || page.at === "done" || page.at === "failed"
                    enabled: backend.busy === ""
                    anchors.right: parent.right
                    anchors.top: parent.top
                    implicitWidth: 38
                    implicitHeight: 38
                    radius: 19
                    fill: Look.tint
                    text: "Another game"
                    onClicked: backend.clearGame()
                    Tip {
                        visible: parent.hovered
                        delay: 500
                        text: parent.text
                    }
                    contentItem: Item { Pic { anchors.centerIn: parent; name: "close"; size: 18 } }
                }
            }
        }
        // ---- A collection: each game in it gets a pack and a save of its own ----
        Section { text: collection.games.length === 2 ? "This file holds two games" : "This file holds " + collection.games.length + " games"; visible: collection.visible }
        Card {
            id: collection
            readonly property var games: page.game.members || []
            width: parent.width
            visible: page.at === "ready" && games.length > 1
            pad: 6
            Repeater {
                model: collection.games
                Setting {
                    required property var modelData
                    readonly property var row: backend.profiles.games.find(g => g.app === modelData.app) || null
                    readonly property var used: row ? row.kits.find(k => k.used) || row.kits[0] || null : null
                    live: false
                    pic: "game"
                    title: modelData.name || modelData.app
                    value: (used ? used.name + ", a" : "A") + " pack and a save of its own"
                }
            }
            Words { width: parent.width; leftPadding: 10; bottomPadding: 6; style: "small"; text: "They are built one after another, from one import." }
        }
        // ---- What is in the game: each file, and a way to take one out ----
        Card {
            id: parts
            property bool open: false
            width: parent.width
            visible: page.at === "ready" && page.game.kind === "files" && (page.game.parts || []).length > 0
            pad: 6
            Setting {
                pic: "layers"
                title: "In this game"
                value: page.game.contents || ""
                onChosen: parts.open = !parts.open
                trailing: Pic { name: "chevron-down"; size: 18; ink: Look.text2; rotation: parts.open ? 180 : 0; anchors.verticalCenter: parent ? parent.verticalCenter : undefined }
            }
            Repeater {
                model: parts.open ? page.game.parts : []
                Setting {
                    required property var modelData
                    sub: true
                    live: false
                    pic: modelData.base ? "game" : modelData.words.indexOf("Update") === 0 ? "update" : "layers"
                    title: modelData.name
                    value: modelData.words
                    trailing: Tap {
                        visible: !modelData.base && page.game.parts.length > 1
                        enabled: backend.busy === "" && !page.rereading
                        implicitWidth: 38
                        implicitHeight: 38
                        radius: 19
                        text: "Remove " + modelData.name
                        onClicked: backend.removeFile(modelData.file)
                        Tip {
                            visible: parent.hovered
                            delay: 500
                            text: "Remove from this game"
                        }
                        contentItem: Item { Pic { anchors.centerIn: parent; name: "close"; size: 18; ink: Look.text2 } }
                    }
                }
            }
        }
        Notice {
            width: parent.width
            visible: page.at === "ready" && (page.game.support === "profile" || page.game.support === "kits" || page.game.support === "newer") && backend.profiles.message !== ""
            title: backend.profiles.message
            bad: backend.profiles.state === "failed"
            Push { visible: backend.profiles.state === "release"; text: "Open releases"; kind: "soft"; pic: "external"; onClicked: backend.open("releases") }
        }
        UpNext { id: upNext; width: parent.width }
        LogCard { id: log; width: parent.width; visible: backend.log.count > 0 }

        side: [
            // ---- The steps ----
            Section { text: "Steps"; first: true; visible: steps.visible },
            Card {
                id: steps
                width: parent.width
                visible: page.at === "building" || page.at === "failed" && stepRows.count > 0
                pad: 10
                Repeater {
                    id: stepRows
                    model: backend.progress.rows || []
                    Item {
                        required property var modelData
                        width: parent.width
                        height: 44
                        Mark {
                            id: stepMark
                            x: 10
                            size: 26
                            anchors.verticalCenter: parent.verticalCenter
                            state_: modelData.state === "now" && page.at === "failed" ? "warn" : modelData.state === "now" && backend.progress.stopping ? "next" : modelData.state
                        }
                        Words {
                            anchors.left: stepMark.right
                            anchors.leftMargin: 14
                            anchors.right: took.left
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            style: "label"
                            font.weight: modelData.state === "now" ? Font.Bold : Font.Medium
                            color: modelData.state === "next" ? Look.text2 : Look.text
                            text: modelData.label
                            elide: Text.ElideRight
                            wrapMode: Text.NoWrap
                        }
                        Words {
                            id: took
                            anchors.right: parent.right
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            style: "small"
                            text: modelData.state === "now" && page.at === "building" && backend.progress.counted ? Math.floor(backend.progress.fraction * 100) + " %" : modelData.took
                        }
                    }
                }
            },

            // ---- What comes next ----
            Section { text: "On the device"; first: true; visible: next.visible },
            Card {
                id: next
                width: parent.width
                visible: page.at === "done" && !backend.result.dryRun
                pad: 6
                Setting {
                    visible: !backend.result.pushed
                    live: false
                    pic: "folder"
                    title: "Put it where your games are"
                    value: page.readyDevices.length > 0
                        ? "Copy it straight to your connected device, or export it to a folder or SD card."
                        : "Export it to a folder or SD card where Peanuts Native looks for games, such as Peanut Roms."
                }
                Setting {
                    live: false
                    pic: "companion"
                    title: "Open Peanuts Native"
                    value: "It finds the game and its pack by itself. A second build on the device is not needed."
                }
            },

            // ---- The build kit it is built with ----
            Section { text: "Build kit"; first: true; visible: kitCard.visible },
            Card {
                id: kitCard
                readonly property var used: page.kit ? page.kit.kits.find(k => k.used) || null : null

                width: parent.width
                visible: page.at === "ready" && page.kit !== null && page.kit.kits.length > 0
                pad: 6
                Setting {
                    live: false
                    pic: "layers"
                    title: kitCard.used ? kitCard.used.name : "Fetched with the build"
                    value: !page.kit ? "" : page.kit.held && page.kit.update ? "Your pick. A newer one is on the Games page."
                         : page.kit.update ? "An update is ready. The build fetches it first."
                         : kitCard.used ? kitCard.used.words : page.kit.size + ", signed by peanuts-kits"
                    trailing: Push { text: "Versions"; kind: "soft"; implicitHeight: 38; Accessible.name: "Versions of the build kit"; onClicked: page.kitWanted(page.game.app) }
                }
                Setting {
                    readonly property var t: page.kit ? page.kit.tests : ({})
                    visible: t.words !== undefined
                    live: false
                    pic: t.asks ? "warning" : "companion"
                    title: t.words || ""
                    value: "Game version " + (t.version || "") + ". " + (t.means || "")
                }
                Setting {
                    visible: page.kit !== null && page.kit.news.length > 0
                    live: false
                    pic: "info"
                    title: "What is new"
                    value: visible ? page.kit.news.map(n => n.text).join("  ·  ") : ""
                }
            },

            // ---- Options ----
            Section { text: "Options"; first: !steps.visible && !kitCard.visible; visible: options.visible },
            Card {
                id: options
                property bool advanced: false

                width: parent.width
                visible: page.at === "ready" && page.game.support !== "phone" || page.at === "failed"
                pad: 6

                Setting {
                    visible: page.game.updates !== undefined && page.game.updates.length > 1
                    live: false
                    pic: "update"
                    title: "Game version"
                    value: "The update that goes into the pack."
                    trailing: Choice {
                        title: "Game version"
                        choices: [{ "key": "", "label": "Newest" }].concat((page.game.updates || []).map(u => ({ "key": String(u.version), "label": u.label })))
                        picked: String(backend.options.update)
                        onPick: key => backend.setOption("update", key)
                    }
                }
                Toggle {
                    pic: "companion"
                    title: "Copy to the phone"
                    on: backend.options.push
                    onText: "After the build, over USB debugging."
                    offText: "The pack stays on this PC. Export it when it is done."
                    onFlipped: to => backend.setOption("push", to)
                }
                Setting {
                    visible: backend.options.push
                    sub: true
                    live: false
                    pic: "link"
                    title: "Phone"
                    value: page.phoneWords()
                    warn: backend.devices.state === "done" && !backend.devices.list.some(d => d.ready)
                    trailing: Row {
                        spacing: 8
                        Choice {
                            visible: backend.devices.list.length > 1
                            title: "Phone"
                            choices: [{ "key": "", "label": "The one connected" }].concat(backend.devices.list.map(d => ({ "key": d.serial, "label": d.name })))
                            picked: backend.options.serial
                            onPick: key => backend.setOption("serial", key)
                        }
                    }
                }
                Setting {
                    pic: "settings"
                    title: "Advanced"
                    value: options.advanced ? "" : page.advancedWords()
                    onChosen: options.advanced = !options.advanced
                    trailing: Pic { name: "chevron-down"; size: 18; ink: Look.text2; rotation: options.advanced ? 180 : 0; anchors.verticalCenter: parent ? parent.verticalCenter : undefined }
                }
                Toggle {
                    visible: options.advanced
                    sub: true
                    pic: "layers"
                    title: "Any update version"
                    on: backend.options.anyVersion
                    onText: "Builds a version the build kit does not know. It may not run."
                    offText: "Only versions the build kit supports."
                    onFlipped: to => backend.setOption("anyVersion", to)
                }
                Toggle {
                    visible: options.advanced && page.game.kind === "files"
                    sub: true
                    pic: "copies"
                    title: "Import again"
                    on: backend.options.forceNup
                    onText: "Makes the .nup again, for example after adding DLC."
                    offText: "A .nup that is up to date is used again."
                    onFlipped: to => backend.setOption("forceNup", to)
                }
                Toggle {
                    visible: options.advanced
                    sub: true
                    pic: "passes"
                    title: "Skip shaders"
                    on: backend.options.noShaders
                    onText: "Only the game's code. The pack does not draw without its shaders."
                    offText: "The pack gets its shaders."
                    onFlipped: to => backend.setOption("noShaders", to)
                }
                Toggle {
                    visible: options.advanced
                    sub: true
                    pic: "terminal"
                    title: "Dry run"
                    on: backend.options.dryRun
                    onText: "Only shows the commands in the log. Nothing is written."
                    offText: "Builds for real."
                    onFlipped: to => backend.setOption("dryRun", to)
                }
            },

            // ---- Files ----
            Section { text: "Files"; first: page.empty; visible: fileRows.visible },
            Card {
                id: fileRows
                width: parent.width
                visible: page.at !== "building" && page.at !== "done"
                pad: 6
                Setting {
                    pic: "key"
                    title: "prod.keys"
                    value: backend.keysFile || "Not chosen. Your own prod.keys open your game files."
                    warn: !backend.keysFile
                    chevron: true
                    onChosen: page.keysWanted()
                }
                Setting {
                    pic: "folder"
                    title: "Save to"
                    value: backend.prefs.output || "Beside the game file"
                    chevron: true
                    onChosen: page.outputWanted()
                    trailing: Push { visible: backend.prefs.output !== ""; text: "Reset"; kind: "quiet"; implicitHeight: 38; onClicked: backend.setPref("output", "") }
                }
            },

            // ---- How it goes, before the first game ----
            Section { text: "How it goes"; visible: how.visible },
            Card {
                id: how
                width: parent.width
                visible: page.empty
                pad: 6
                Setting { live: false; pic: "game"; title: "Add your game"; value: "Dumped from your own console, with its update and DLC." }
                Setting { live: false; pic: "build"; title: "Build it here"; value: "Once for each game. A PC does it much faster than the device." }
                Setting { live: false; pic: "share"; title: "Take it to the device"; value: "Export it, or copy it over USB. Peanuts Native finds it by itself." }
            }
        ]
    }

    // ---- Stop one game or the whole list ----
    Popup {
        id: stopChoice
        anchors.centerIn: Overlay.overlay
        width: 440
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
            Words { text: "Stop what?"; style: "heading" }
            Words {
                width: parent.width
                style: "body"
                color: Look.text2
                text: (backend.upNext.waiting === 1 ? "1 more task waits" : backend.upNext.waiting + " more tasks wait") + ". Finished parts are kept."
            }
            Flow {
                width: parent.width
                topPadding: 10
                spacing: 10
                Push { id: stopOne; text: "Stop this game"; kind: "danger"; onClicked: { stopChoice.close(); backend.stop() } }
                Push { text: "Stop this game and the rest of the list"; kind: "danger"; onClicked: { stopChoice.close(); backend.upNext.stopAll() } }
                Push { id: keepBuilding; text: "Keep building"; kind: "soft"; onClicked: stopChoice.close() }
            }
        }
        onOpened: keepBuilding.forceActiveFocus()
    }

    // ---- Words ----
    function version() {
        const picked = backend.options.update
        const found = (game.updates || []).find(u => String(u.version) === String(picked))
        const label = found ? found.label : game.version
        return label ? "Version " + label : ""
    }
    function verdict() {
        if (game.checked === "bad")
            return ["A file is damaged or incomplete", "The log names it. Your files are unchanged."]
        if (game.support === "profile")
            return ["This game has no build kit yet", "Look for updates of the build kits. If it is still missing, the game is not supported yet."]
        if (game.support === "kits" && backend.profiles.state === "updating")
            return ["Getting the list of games", "Whether this game builds is known in a moment."]
        if (game.support === "kits")
            return ["Whether this game builds is not known yet", backend.kits.allowed
                    ? "The list of games Peanuts Native builds comes from GitHub with the kits. Get it to see this game's versions."
                    : "The list of games Peanuts Native builds comes from GitHub with the kits. Nothing is fetched before you allow it."]
        if (game.support === "newer")
            return ["The build kit of this game needs Peanuts Native " + game.needs, "The builder takes it as soon as its packer is of that version. Look for updates now and then."]
        if (game.support === "phone")
            return ["This game has to be built on the device", "A step of it only works in Peanuts Native. Copy the game files there and use Build."]
        if (game.support === "version" && !forced) {
            const wanted = game.wanted && game.wanted.version !== undefined
            const how = !wanted ? "" : game.kind === "files" ? " Add it with Add update or DLC." : " Build it from the game files with that update."
            return ["This version is not supported yet", (game.needs || "Supported: " + game.supported + ".") + how]
        }
        if (game.tight)
            return ["Space is tight", "The import needs about " + game.need + ", " + game.free + " is free."]
        if (game.support === "version")
            return ["Ready to build", "The build kit does not know this version. It may not run."]
        return ["Ready to build", game.kind === "files" && game.free ? game.free + " free where it is saved." : ""]
    }
    function outcome() {
        const r = backend.result
        if (r.dryRun)
            return ["Dry run finished", "The log has the commands. Nothing was written."]
        if (backend.busy === "export")
            return ["Exporting", "Keep the phone or the card connected."]
        if (r.exported)
            return ["Exported for your phone", r.exported]
        if (r.pushed)
            return ["Built and copied to the phone", "Open Peanuts Native, the game is in the library. It took " + r.took + "."]
        return ["Ready for your device", page.readyDevices.length > 0
            ? "The build took " + r.took + ". Copy it to your device or export it to a folder."
            : "The build took " + r.took + ". Export it to a folder or an SD card."]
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
            return "Allow USB debugging on " + found[0].name + ", then look again."
        return backend.devices.state === "done" ? "No phone found. Turn on USB debugging and plug it in." : ""
    }
    function advancedWords() {
        const o = backend.options
        const on = [[o.anyVersion, "any update version"], [o.forceNup, "import again"], [o.noShaders, "skip shaders"], [o.dryRun, "dry run"]].filter(x => x[0]).map(x => x[1])
        return on.length ? "On: " + on.join(", ") : "For testing and special cases."
    }
}
