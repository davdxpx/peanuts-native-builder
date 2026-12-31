// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// Every device that plays Peanuts Native: cards on a wide window, a list at its smallest; the picked one beside them or on its own.
AppPage {
    id: page

    readonly property var hub: backend.hub
    readonly property bool wide: usable >= 980
    property string picked: ""
    readonly property var chosen: hub.cards.find(c => c.serial === picked && !c["new"]) || (wide ? hub.cards.find(c => !c["new"]) || null : null)
    readonly property bool alone: !wide && chosen !== null

    function show(serial) { picked = serial }   // the panel's Show the device
    onAloneChanged: flick.contentY = 0

    WatchNotice { width: parent.width }

    // ---- No devices yet ----
    Card {
        width: parent.width
        visible: page.hub.cards.length === 0
        radius: 24
        pad: 30
        Item {
            width: parent.width
            height: Math.max(empty.implicitHeight, page.height - 60)
            Column {
                id: empty
                width: Math.min(parent.width, 560)
                anchors.centerIn: parent
                spacing: 8
                DevicePicture { name: "phone"; side: 112; anchors.horizontalCenter: parent.horizontalCenter }
                Item { width: 1; height: 10 }
                Words { width: parent.width; horizontalAlignment: Text.AlignHCenter; text: "Plug in a device with USB debugging on"; style: "title" }
                Words { width: parent.width; horizontalAlignment: Text.AlignHCenter; text: "The builder knows it from then on, even while it is unplugged."; color: Look.text2 }
                Item { width: 1; height: 10 }
                Card {
                    width: parent.width
                    pad: 6
                    Setting { live: false; pic: "info"; title: "1. Settings › About phone"; value: "Tap Build number seven times. Developer options are now on." }
                    Setting { live: false; pic: "settings"; title: "2. Settings › System › Developer options"; value: "Turn on USB debugging." }
                    Setting { live: false; pic: "share"; title: "3. Plug it into this PC"; value: "Allow USB debugging when the device asks, and tick Always allow from this computer." }
                }
                Words {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    style: "small"
                    text: "Some brands need one more switch. On Xiaomi devices, turn on Install via USB in Developer options too."
                }
                Item { width: 1; height: 8 }
                Push { text: "Pair over Wi-Fi"; kind: "soft"; pic: "link"; anchors.horizontalCenter: parent.horizontalCenter; onClicked: pair.open() }
            }
        }
    }

    // ---- Above the cards ----
    Item {
        width: parent.width
        height: 48
        visible: page.hub.cards.length > 0 && !page.alone
        Rectangle {   // on a patch of the page's colour, so a peanut never runs through it
            anchors.fill: count
            anchors.margins: -6
            anchors.leftMargin: -10
            anchors.rightMargin: -10
            radius: 10
            color: Look.bg
            opacity: 0.8
        }
        Words { id: count; anchors.verticalCenter: parent.verticalCenter; style: "heading"; wrapMode: Text.NoWrap; text: page.countWords() }
        Push { id: pairButton; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; text: "Pair over Wi-Fi"; kind: "soft"; pic: "link"; onClicked: pair.open() }
        Push {
            anchors.right: pairButton.left
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            text: "Bring all devices up to date"
            kind: "tonal"
            pic: "build"
            visible: page.hub.cards.filter(c => !c["new"]).length > 1 && parent.width - count.implicitWidth - pairButton.width > 330
            onClicked: backend.upNext.bringAll()
        }
    }

    Split {
        visible: page.hub.cards.length > 0
        share: 0.55

        // ---- The cards (wide) ----
        Flow {
            id: grid
            readonly property int columns: Math.max(1, Math.floor((width + 12) / 300))
            readonly property real tile: (width - 12 * (columns - 1)) / columns
            width: parent.width
            spacing: 12
            visible: page.wide
            Repeater {
                model: page.wide ? page.hub.cards : []
                Tap {
                    id: card
                    required property var modelData
                    readonly property bool on: page.chosen !== null && page.chosen.serial === modelData.serial
                    width: grid.tile
                    implicitHeight: tileWords.implicitHeight + 32
                    radius: Look.cardRadius
                    fill: Look.card
                    edge: on ? Look.accent : Look.cardStroke
                    enabled: !modelData["new"]
                    text: modelData.name + ", " + modelData.seen + ", " + modelData.line
                    onClicked: page.picked = modelData.serial
                    contentItem: Item {
                        DevicePicture { id: art; x: 16; y: 16; side: 64; name: card.modelData.picture; away: !card.modelData.connected && !card.modelData["new"] }
                        Column {
                            id: tileWords
                            anchors.left: art.right
                            anchors.leftMargin: 14
                            anchors.right: parent.right
                            anchors.rightMargin: 16
                            y: 16
                            spacing: 4
                            DeviceWords { width: parent.width; card: card.modelData }
                        }
                    }
                }
            }
        }

        // ---- The list (at the smallest size) ----
        Card {
            width: parent.width
            pad: 6
            visible: !page.wide && !page.alone
            Repeater {
                model: !page.wide && !page.alone ? page.hub.cards : []
                Setting {
                    id: row
                    required property var modelData
                    implicitHeight: Math.max(76, rowWords.implicitHeight + 20)
                    text: modelData.name + ", " + modelData.seen + ", " + modelData.line
                    chevron: !modelData["new"]
                    live: !modelData["new"]
                    onChosen: page.picked = modelData.serial
                    contentItem: Item {
                        DevicePicture { id: rowArt; x: 8; side: 52; name: row.modelData.picture; away: !row.modelData.connected && !row.modelData["new"]; anchors.verticalCenter: parent.verticalCenter }
                        Column {
                            id: rowWords
                            anchors.left: rowArt.right
                            anchors.leftMargin: 14
                            anchors.right: parent.right
                            anchors.rightMargin: 40
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 3
                            DeviceWords { width: parent.width; card: row.modelData }
                        }
                        Pic { visible: row.chevron; name: "chevron-right"; size: 18; ink: Look.text2; anchors.right: parent.right; anchors.rightMargin: 10; anchors.verticalCenter: parent.verticalCenter }
                    }
                }
            }
        }

        SessionsSection {
            visible: page.wide && all.length > 0
            width: parent.width
            card: page.wide ? page.chosen : null
            onCardWanted: one => sessionCard.show(card.serial, one)
            onReportWanted: one => testReport.show(card.serial, one)
        }

        DeviceDetails {
            visible: page.alone
            width: parent.width
            card: page.alone ? page.chosen : null
            back: true
            onBackWanted: page.picked = ""
            onRenameWanted: rename.ask()
            onForgetWanted: forget.ask()
            onPairWanted: pair.open()
            onCleanUpWanted: cleanUp.ask()
            onSavesWanted: game => saves.ask(game)
        }
        SessionsSection {
            visible: page.alone && all.length > 0
            width: parent.width
            card: page.alone ? page.chosen : null
            onCardWanted: one => sessionCard.show(card.serial, one)
            onReportWanted: one => testReport.show(card.serial, one)
        }

        side: [
            DeviceDetails {
                visible: page.wide && page.chosen !== null
                width: parent.width
                card: page.wide ? page.chosen : null
                onRenameWanted: rename.ask()
                onForgetWanted: forget.ask()
                onPairWanted: pair.open()
                onCleanUpWanted: cleanUp.ask()
                onSavesWanted: game => saves.ask(game)
            }
        ]
    }

    function countWords() {
        const on = hub.cards.filter(c => c.connected).length, all = hub.cards.length
        return (on === 1 ? "1 device connected" : on + " devices connected") + (all > on ? ", " + (all - on) + " away" : "")
    }

    SessionCardSheet { id: sessionCard }
    ReportSheet { id: testReport }

    // ---- Rename ----
    Popup {
        id: rename
        property var card: null
        function ask() { card = page.chosen; name.text = card.name; open() }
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
            spacing: 12
            Words { width: parent.width; text: "Rename the device"; style: "heading" }
            Field { id: name; width: parent.width; label: "Name"; onAccepted: done.click() }
            Row {
                topPadding: 6
                spacing: 10
                anchors.right: parent.right
                Push { text: "Cancel"; kind: "soft"; onClicked: rename.close() }
                Push { id: done; text: "Rename"; kind: "primary"; enabled: name.text.trim() !== ""; onClicked: { page.hub.rename(rename.card.serial, name.text); rename.close() } }
            }
        }
        onOpened: { name.forceActiveFocus(); name.selectAll() }
    }

    // ---- Forget ----
    Popup {
        id: forget
        property var card: null
        function ask() { card = page.chosen; open() }
        anchors.centerIn: Overlay.overlay
        width: 460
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
            Words { width: parent.width; text: "Forget " + (forget.card ? forget.card.name : "") + "?"; style: "heading" }
            Words { width: parent.width; color: Look.text2; text: "This PC no longer remembers it, its name or what was on it. Nothing on the device changes. Plug it in again and it is a new device." }
            Row {
                topPadding: 10
                spacing: 10
                anchors.right: parent.right
                Push { id: keep; text: "Cancel"; kind: "soft"; onClicked: forget.close() }
                Push { text: "Forget"; kind: "danger"; onClicked: { page.hub.forget(forget.card.serial); page.picked = ""; forget.close() } }
            }
        }
        onOpened: keep.forceActiveFocus()
    }

    // ---- Clean up: it names every file and its size before anything goes ----
    Popup {
        id: cleanUp
        objectName: "cleanUp"
        property var card: null
        readonly property var files: card ? (card.leftovers || []).filter(x => x.clean) : []
        function ask() { card = page.chosen; open() }
        anchors.centerIn: Overlay.overlay
        width: Math.min(560, page.width - 40)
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
            Words { width: parent.width; text: "Remove " + (cleanUp.card ? cleanUp.card.cleanSize + " from the " + cleanUp.card.name : "") + "?"; style: "heading" }
            Words { width: parent.width; color: Look.text2; text: "These files go from the device. Games, saves and the packs the app uses stay. A file that changed since it was read is left as it is." }
            Flickable {
                width: parent.width
                height: Math.min(contentHeight, Math.max(160, (Overlay.overlay ? Overlay.overlay.height : 600) - 280))
                contentHeight: cleanList.implicitHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: Scroller {}
                Column {
                    id: cleanList
                    width: parent.width
                    spacing: 6
                    Repeater {
                        model: cleanUp.files
                        Words {
                            required property var modelData
                            width: parent.width
                            style: "small"
                            text: modelData.sizeWords + "  ·  " + modelData.when + "  ·  " + modelData.path
                            wrapMode: Text.WrapAnywhere
                        }
                    }
                }
            }
            Row {
                topPadding: 10
                spacing: 10
                anchors.right: parent.right
                Push { id: keepFiles; text: "Cancel"; kind: "soft"; onClicked: cleanUp.close() }
                Push { text: "Remove"; kind: "danger"; onClicked: { backend.watch.cleanUp(cleanUp.card.serial, cleanUp.files); cleanUp.close() } }
            }
        }
        onOpened: keepFiles.forceActiveFocus()
    }

    // ---- A game's saves: the backups of every device, and putting one on this device after its question ----
    Popup {
        id: saves
        objectName: "saves"
        property string serial: ""
        readonly property var card: page.hub.cards.find(c => c.serial === serial) || null
        property var game: ({})
        property var found: ({})
        property string chosen: ""
        function ask(g) { serial = page.chosen ? page.chosen.serial : ""; game = g; chosen = ""; refresh(); open() }
        function refresh() { found = card ? backend.saves.forGame(card.serial, game.title_id || "") : ({}) }
        readonly property bool can: card !== null && card.connected === true && card.state === "ready" && backend.saves.busy === "" && !found.picked && !found.unreadable
        anchors.centerIn: Overlay.overlay
        width: Math.min(560, page.width - 40)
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
            Words { width: parent.width; text: "Saves of " + (saves.game.name || ""); style: "heading" }
            Words {
                width: parent.width
                color: Look.text2
                text: saves.found.picked ? "Save in a folder you picked: not backed up. The PC backs up and puts back only the saves in the app's own folder."
                    : saves.found.unreadable ? "The app keeps this save so that USB debugging may not read it, so the PC cannot back it up, and puts no other save in its place."
                    : (saves.found.rows || []).length ? "Backups of this game from every device. Pick one to put it on the " + (saves.card ? saves.card.name : "") + "."
                    : "No backups yet. The PC backs up the saves each time the device connects."
            }
            Flickable {
                width: parent.width
                height: Math.min(contentHeight, Math.max(160, (Overlay.overlay ? Overlay.overlay.height : 600) - 280))
                contentHeight: savesCard.implicitHeight
                clip: true
                visible: (saves.found.rows || []).length > 0
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: Scroller {}
                Card {
                    id: savesCard
                    width: parent.width
                    pad: 6
                    Repeater {
                        model: saves.found.rows || []
                        Setting {
                            required property var modelData
                            pic: saves.chosen === modelData.id ? "check" : "copies"
                            fill: saves.chosen === modelData.id ? Look.tint : "transparent"
                            title: modelData.title
                            value: modelData.value
                            Accessible.role: Accessible.RadioButton
                            Accessible.checked: saves.chosen === modelData.id
                            onChosen: saves.chosen = modelData.id
                        }
                    }
                }
            }
            Row {
                topPadding: 10
                spacing: 10
                anchors.right: parent.right
                Push { id: closeSaves; text: "Close"; kind: "soft"; onClicked: saves.close() }
                Item {
                    visible: (saves.found.rows || []).length > 0
                    width: putSaveBtn.implicitWidth
                    height: putSaveBtn.implicitHeight
                    HoverHandler { id: putSaveTip }
                    Tip {
                        visible: !putSaveBtn.enabled && putSaveBtn.tip !== "" && putSaveTip.hovered
                        text: putSaveBtn.tip
                    }
                    Push {
                        id: putSaveBtn
                        text: backend.saves.busy === "put" ? "Putting it on" : "Put this save on the " + (saves.card ? saves.card.name : "")
                        kind: "primary"
                        enabled: saves.can && saves.chosen !== ""
                        tip: saves.card && !saves.card.connected ? "Plug it in first" : saves.card && saves.card.state === "game" ? "Not while a game runs" : ""
                        onClicked: restore.ask()
                    }
                }
            }
        }
        onOpened: closeSaves.forceActiveFocus()
        Connections {
            target: backend.saves
            function onChanged() { if (saves.opened) saves.refresh() }
        }
    }

    Popup {
        id: restore
        objectName: "restore"
        property string words: ""
        function ask() { words = backend.saves.ask(saves.card.serial, saves.game.title_id, saves.game.name, saves.chosen); open() }
        anchors.centerIn: Overlay.overlay
        width: Math.min(520, page.width - 40)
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
            Words { width: parent.width; text: restore.words; style: "heading" }
            Words { width: parent.width; color: Look.text2; text: "The PC writes the save beside the one there and swaps it in once it is checked. No game may run meanwhile." }
            Row {
                topPadding: 10
                spacing: 10
                anchors.right: parent.right
                Push { id: keepSave; text: "Cancel"; kind: "soft"; onClicked: restore.close() }
                Push {
                    text: "Put it on the " + (saves.card ? saves.card.name : "")
                    kind: "primary"
                    onClicked: { backend.saves.put(saves.card.serial, saves.game.title_id, saves.chosen); restore.close(); saves.close() }
                }
            }
        }
        onOpened: keepSave.forceActiveFocus()
    }

    // ---- The live log follows the device shown here ----
    Binding {
        target: backend.reports
        property: "watching"
        value: page.shown && page.chosen !== null && page.chosen.connected === true ? page.chosen.serial : ""
    }

    // ---- A report was made: its folder, what is in it, and its text to copy. The PC posts nothing ----
    Popup {
        id: made
        objectName: "report"
        readonly property var report: backend.reports.report
        anchors.centerIn: Overlay.overlay
        width: Math.min(640, page.width - 40)
        padding: 24
        modal: true
        focus: true
        property Item returnFocus: null
        onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
        Overlay.modal: Rectangle { color: "#8C000000" }
        background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
        contentItem: Column {
            spacing: 10
            Words { width: parent.width; text: "The report about " + (made.report.name || "the game") + " is ready"; style: "heading" }
            Words {
                width: parent.width
                color: Look.text2
                text: "Its folder is open. Write what happened and what you expected in report.md, then post it yourself where you report problems. Your folders show as <your folder>, and the device's serial number is left out."
            }
            Words { width: parent.width; style: "small"; text: made.report.folder || ""; wrapMode: Text.WrapAnywhere }
            Repeater {
                model: made.report.files || []
                Words {
                    required property var modelData
                    width: parent.width
                    style: "small"
                    text: modelData.size + "  ·  " + modelData.name
                    wrapMode: Text.WrapAnywhere
                }
            }
            Rectangle {
                width: parent.width
                height: Math.max(110, Math.min(220, page.height - 430))   // the popup fits the smallest window
                radius: 14
                color: Look.bg
                Flickable {
                    id: preview
                    anchors.fill: parent
                    anchors.margins: 12
                    clip: true
                    contentHeight: reportText.implicitHeight
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: Scroller {}
                    Text {
                        id: reportText
                        width: preview.width - 10
                        text: made.report.text || ""
                        textFormat: Text.PlainText
                        wrapMode: Text.WrapAnywhere
                        font.family: Look.mono
                        font.pixelSize: 12
                        lineHeight: 1.2
                        color: Look.text
                    }
                }
            }
            Row {
                topPadding: 6
                spacing: 10
                anchors.right: parent.right
                Push { text: "Open the folder"; kind: "soft"; pic: "folder"; onClicked: backend.reports.openFolder() }
                Push { text: "Close"; kind: "soft"; onClicked: made.close() }
                Push { id: copyText; text: "Copy text"; kind: "primary"; pic: "copies"; onClicked: backend.reports.copyText() }
            }
        }
        onOpened: { preview.contentY = 0; copyText.forceActiveFocus() }
        onClosed: {
            backend.reports.closeReport()
            if (returnFocus && returnFocus.visible && returnFocus.enabled)
                returnFocus.forceActiveFocus()
        }
        Connections {
            target: backend.reports
            function onReportChanged() { if (backend.reports.report.folder) made.open() }
        }
    }

    // ---- Pair over Wi-Fi ----
    Popup {
        id: pair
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
            Words { width: parent.width; text: "Pair over Wi-Fi"; style: "heading" }
            Words {
                width: parent.width
                color: Look.text2
                text: "On the device (Android 11 and later), open Developer options › Wireless debugging and turn it on. Tap Pair device with pairing code, then type what it shows. The device and this PC need the same Wi-Fi."
            }
            Field {
                id: code
                width: parent.width
                label: "Wi-Fi pairing code"
                hint: "Six digits"
                inputMethodHints: Qt.ImhDigitsOnly
                maximumLength: 6
                validator: RegularExpressionValidator { regularExpression: /\d{0,6}/ }
                onAccepted: address.forceActiveFocus()
            }
            Field { id: address; width: parent.width; label: "IP address and port"; hint: "For example 192.168.1.20:37123"; onAccepted: go.click() }
            Words {
                width: parent.width
                style: "small"
                text: "Android turns Wireless debugging off when it restarts or changes networks. Turn it on again and the device comes back by itself. The cable always works."
            }
            Row {
                topPadding: 6
                spacing: 10
                anchors.right: parent.right
                Push { text: "Cancel"; kind: "soft"; onClicked: pair.close() }
                Mark { visible: page.hub.busy === "pair"; size: 22; state_: "now"; anchors.verticalCenter: parent.verticalCenter }
                Push {
                    id: go
                    text: page.hub.busy === "pair" ? "Pairing" : "Pair"
                    kind: "primary"
                    enabled: page.hub.busy === "" && code.text.length === 6 && address.text.indexOf(":") > 0
                    onClicked: page.hub.pair(code.text, address.text)
                }
            }
        }
        onOpened: { code.text = ""; address.text = ""; code.forceActiveFocus() }
        Connections {
            target: page.hub
            function onPaired(ok) { if (ok) pair.close() }
        }
    }
}
