// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic

// One device: who it is, its app, its storage, its games once they were read, and what can be done with it.
Column {
    id: details

    property var card: null
    property bool back: false   // its own view at the smallest size: a way back to the list
    readonly property var c: card || ({})
    readonly property var hub: backend.hub
    readonly property bool trouble: ["unauthorized", "noperm", "offline", "broken", "noapp", "lostapp", "oldapp", "game"].indexOf(c.state) >= 0

    signal backWanted()
    signal renameWanted()
    signal forgetWanted()
    signal pairWanted()
    signal cleanUpWanted()
    signal savesWanted(var game)

    spacing: 12

    Push { visible: details.back; text: "All devices"; kind: "soft"; pic: "companion"; onClicked: details.backWanted() }

    Card {
        width: parent.width
        spacing: 14
        Row {
            width: parent.width
            spacing: 18
            DevicePicture { id: art; side: 96; name: details.c.picture || "phone"; away: !details.c.connected }
            Column {
                width: parent.width - art.width - 18
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Words { width: parent.width; text: details.c.name || ""; style: "name"; Accessible.role: Accessible.Heading }
                Words { width: parent.width; text: details.c.seen || ""; style: "small" }
                Chip { text: details.c.line || ""; warn: details.trouble || !details.c.connected }
            }
        }
        Notice {
            width: parent.width
            visible: details.trouble
            bad: details.c.state !== "game"
            title: details.c.line || ""
            advice: details.c.state === "oldapp" ? "Open the app's Settings › Updates. The PC talks to Peanuts Native 0.1.10 and later."
                  : details.c.state === "noapp" ? "Set up installs it from this PC, with the games that fit and your saves."
                  : details.c.state === "lostapp" ? "Choose the app the PC looks after in App below. Nothing goes to another app before you choose."
                  : details.c.state === "game" ? "The PC only looks while a game runs. It sends nothing to the device."
                  : details.c.state === "unauthorized" ? "The device asks whether to allow this PC. Tick Always allow from this computer."
                  : details.c.state === "noperm" ? "Linux lets adb open a USB device only with a udev rule. Your distribution has them: android-sdk-platform-tools-common on Debian and Ubuntu, android-udev on Arch."
                  : ""
        }
    }

    Card {
        width: parent.width
        pad: 6
        Setting {
            live: false
            pic: "companion"
            title: "App"
            value: details.c.appWords || ""
            warn: details.c.state === "noapp" || details.c.state === "lostapp" || details.c.state === "oldapp"
            trailing: Choice {
                visible: (details.c.apps || []).length > 1 || details.c.state === "lostapp"
                title: "Change app"
                choices: details.c.apps || []
                picked: details.c.app || ""
                none: "Choose the app"
                onPick: key => details.hub.chooseApp(details.c.serial, key)
            }
        }
        Repeater {
            model: details.c.storages || []
            Setting {
                required property var modelData
                live: false
                pic: "storage"
                title: modelData.label
                value: modelData.space + (modelData.gamesHere ? " · Game folder" : "")
            }
        }
        Setting {
            visible: (details.c.storages || []).length === 0
            live: false
            pic: "storage"
            title: "Storage"
            value: details.c.space || "Not read yet"
        }
        Setting { live: false; pic: "info"; title: "Model"; value: details.modelWords() + (details.c.android ? ", Android " + details.c.android : "") }
        Setting { live: false; pic: "cores"; title: "Graphics"; value: details.c.gpu || "Unknown"; visible: details.c.gpu !== undefined }
    }

    Card {
        width: parent.width
        pad: 6
        visible: (details.c.games || []).length > 0 || details.c.stale !== undefined && details.c.connected === true
        Row {
            width: parent.width - 20
            x: 10
            spacing: 10
            Words {
                width: parent.width - again.width - 10
                anchors.verticalCenter: parent.verticalCenter
                text: "Games" + (details.c.asOf ? ", " + details.c.asOf.charAt(0).toLowerCase() + details.c.asOf.slice(1) : "")
                style: "heading"
                Accessible.role: Accessible.Heading
            }
            Row {
                spacing: 8
                anchors.verticalCenter: parent.verticalCenter
                Mark {
                    visible: backend.watch.reading.indexOf(details.c.serial) >= 0
                    size: 20
                    state_: "now"
                    anchors.verticalCenter: parent.verticalCenter
                }
                Push {
                    id: again
                    readonly property bool looking: backend.watch.reading.indexOf(details.c.serial) >= 0
                    text: looking ? "Looking" : "Look again"
                    kind: "soft"
                    pic: "search"
                    enabled: !looking && details.c.connected === true && details.c.state === "ready"
                    onClicked: backend.watch.lookAgain(details.c.serial)
                }
            }
        }
        Words { visible: !!details.c.stale; x: 10; width: parent.width - 20; text: details.c.stale || ""; style: "small"; color: Look.danger }
        Repeater {
            model: details.c.games || []
            Setting {
                id: gameRow
                required property var modelData
                readonly property var stop: (backend.reports.stops[details.c.serial] || {})[modelData.title_id] || null   // its last run did not end normally
                live: false
                pic: stop || modelData.state === "update_app" || modelData.state === "update_builder" || modelData.state === "build" ? "warning" : modelData.state === "ready" ? "check" : "game"
                warn: !!stop || modelData.state === "update_app" || modelData.state === "update_builder" || modelData.state === "build"
                title: modelData.name || ""
                value: (stop ? stop.words + " · " : "") + (modelData.line || "")
                       + (modelData.action && modelData.state !== "copying" ? (/\.$/.test(modelData.line) ? " " : ". ") + modelData.action : "")
                trailing: Row {
                    spacing: 8
                    Mark {
                        visible: !!gameRow.stop && backend.reports.making === gameRow.stop.run
                        size: 20
                        state_: "now"
                        anchors.verticalCenter: parent.verticalCenter
                    }
                    Push {
                        visible: !!gameRow.stop
                        readonly property bool making: !!gameRow.stop && backend.reports.making === gameRow.stop.run
                        text: making ? "Making report" : "Make a report"
                        kind: "tonal"
                        pic: "log"
                        implicitHeight: 38
                        enabled: backend.reports.making === ""
                        Accessible.name: "Make a report about " + (modelData.name || "")
                        onClicked: backend.reports.make(details.c.serial, gameRow.stop.run)
                    }
                    Push { text: "Saves"; kind: "soft"; implicitHeight: 38; Accessible.name: "Saves of " + (modelData.name || ""); onClicked: details.savesWanted(modelData) }
                }
            }
        }
    }

    Card {
        width: parent.width
        pad: 6
        visible: (details.c.leftovers || []).length > 0
        Words { x: 10; width: parent.width - 20; text: "Leftovers"; style: "heading"; Accessible.role: Accessible.Heading }
        Repeater {
            model: details.c.leftovers || []
            Setting {
                required property var modelData
                live: false
                pic: modelData.action === "move" ? "share" : "storage"
                title: modelData.name || ""
                value: modelData.words + (modelData.sizeWords ? " · " + modelData.sizeWords : "")
                       + (modelData.action === "move" ? ". Move it to the PC" : modelData.action === "" ? ". Outside the folders the PC looks after" : "")
            }
        }
        Row {
            x: 10
            topPadding: 6
            bottomPadding: 4
            Item {
                visible: !!details.c.cleanSize
                width: cleanUpBtn.implicitWidth
                height: cleanUpBtn.implicitHeight
                HoverHandler { id: cleanUpTip }
                Tip {
                    visible: !cleanUpBtn.enabled && cleanUpBtn.tip !== "" && cleanUpTip.hovered
                    text: cleanUpBtn.tip
                }
                Push {
                    id: cleanUpBtn
                    text: details.hub.busy === "clean" ? "Cleaning up" : "Clean up " + (details.c.cleanSize || "")
                    kind: "danger"
                    pic: "close"
                    enabled: details.c.connected === true && details.c.state === "ready" && details.hub.busy === ""
                    tip: details.c.connected ? "" : "Plug it in first"
                    onClicked: details.cleanUpWanted()
                }
            }
        }
    }

    Flow {
        width: parent.width
        spacing: 10
        Push {
            text: "Set up"
            kind: "primary"
            pic: "build"
            visible: details.c.setup === true
            onClicked: backend.setup.open(details.c.serial)
        }
        Item {
            visible: details.c.update === true
            width: updateAppBtn.implicitWidth
            height: updateAppBtn.implicitHeight
            HoverHandler { id: updateAppTip }
            Tip {
                visible: !updateAppBtn.enabled && updateAppBtn.tip !== "" && updateAppTip.hovered
                text: updateAppBtn.tip
            }
            Push {
                id: updateAppBtn
                readonly property string words: backend.setup.updating[details.c.serial] || ""
                text: words || "Update Peanuts Native"
                kind: "primary"
                pic: "update"
                enabled: details.c.connected === true && words === ""
                tip: details.c.connected ? "" : "Plug it in first"
                onClicked: backend.setup.update(details.c.serial)
            }
        }
        Push {
            text: "Bring it up to date"
            kind: "primary"
            pic: "build"
            visible: (details.c.games || []).some(g => ["build", "update_pc", "newer"].indexOf(g.state) >= 0) || (details.c.leftovers || []).length > 0
            tip: details.c.connected ? "" : "It runs when the device is plugged in"
            onClicked: backend.upNext.bring([details.c.serial])
        }
        Item {
            width: openAppBtn.implicitWidth
            height: openAppBtn.implicitHeight
            HoverHandler { id: openAppTip }
            Tip {
                visible: !openAppBtn.enabled && openAppBtn.tip !== "" && openAppTip.hovered
                text: openAppBtn.tip
            }
            Push {
                id: openAppBtn
                text: details.hub.busy === "open" ? "Opening" : "Open Peanuts Native"
                kind: "tonal"
                pic: "play"
                enabled: details.c.connected === true && details.c.state === "ready" && details.hub.busy === ""
                tip: details.c.state === "game" ? "Not while a game runs" : ""
                onClicked: details.hub.openApp(details.c.serial)
            }
        }
        Push { text: "Rename"; pic: "settings"; enabled: details.c.serial !== undefined; onClicked: details.renameWanted() }
        Push { text: "Pair over Wi-Fi"; pic: "link"; onClicked: details.pairWanted() }
        Item {
            width: forgetBtn.implicitWidth
            height: forgetBtn.implicitHeight
            HoverHandler { id: forgetTip }
            Tip {
                visible: !forgetBtn.enabled && forgetBtn.tip !== "" && forgetTip.hovered
                text: forgetBtn.tip
            }
            Push {
                id: forgetBtn
                text: "Forget"
                kind: "danger"
                enabled: !details.c.connected
                tip: enabled ? "" : "Unplug it first"
                onClicked: details.forgetWanted()
            }
        }
    }

    LiveLog {
        width: parent.width
        visible: backend.prefs.liveLog === "on" && details.c.connected === true
        name: details.c.name || ""
    }

    function modelWords() {
        const maker = c.maker || "", model = c.model || ""
        return maker && !model.toLowerCase().startsWith(maker.toLowerCase()) ? maker + " " + model : model
    }
}
