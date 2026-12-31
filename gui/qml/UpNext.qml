// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic

// Tasks: builds one after another and device work beside them; the summary of the last run, what still waits from the last time, and the list.
Column {
    id: list

    readonly property var queue: backend.upNext
    readonly property bool idle: !queue.isRunning && backend.state !== "building" && backend.state !== "reading" && backend.busy === ""
    readonly property var waitButtons: [["Move up", "chevron-down", 180], ["Move down", "chevron-down", 0], ["Remove", "close", 0]]
    readonly property var stopButtons: [["Stop", "close", 0]]
    readonly property bool showStart: queue.waiting > 0 && !queue.isRunning && queue.restoredCount === 0
    readonly property bool showClear: queue.finishedCount > 0
    property int modelRev: 0

    Connections {
        target: queue.model
        function onDataChanged() { list.modelRev++ }
        function onModelReset() { list.modelRev++ }
    }

    spacing: 12
    visible: queue.model.count > 0 || queue.summaryCard.words !== undefined

    // ---- How the last run went ----
    Card {
        id: summary
        width: parent.width
        visible: queue.summaryCard.words !== undefined && !queue.isRunning
        radius: 24
        pad: 20
        Item {
            width: parent.width
            implicitHeight: Math.max(sumMark.height, sumWords.implicitHeight)
            Mark { id: sumMark; size: 34; state_: queue.summaryCard.bad ? "warn" : "done" }
            Column {
                id: sumWords
                anchors.left: sumMark.right
                anchors.leftMargin: 14
                anchors.right: sumClose.left
                anchors.rightMargin: 8
                spacing: 8
                Words { width: parent.width; topPadding: 4; style: "heading"; text: queue.summaryCard.words || ""; Accessible.role: Accessible.Heading }
                Flow {
                    width: parent.width
                    spacing: 8
                    Repeater {
                        model: queue.summaryCard.games || []
                        Push {
                            required property var modelData
                            text: modelData.name
                            kind: "soft"
                            implicitHeight: 38
                            pic: modelData.state === "ready" || modelData.state === "copied" ? "check" : "warning"
                            enabled: list.idle
                            onClicked: queue.openEntry(modelData.id)
                        }
                    }
                }
            }
            Tap {
                id: sumClose
                anchors.right: parent.right
                implicitWidth: 34
                implicitHeight: 34
                radius: 17
                fill: Look.tint
                text: "Close"
                onClicked: queue.dismissSummary()
                contentItem: Item { Pic { anchors.centerIn: parent; name: "close"; size: 16 } }
            }
        }
    }

    // ---- Waiting from the last time ----
    Notice {
        width: parent.width
        visible: queue.restoredCount > 0 && queue.waiting > 0 && !queue.isRunning
        bad: false
        title: queue.waiting === 1 ? "1 task is still waiting" : queue.waiting + " tasks are still waiting"
        advice: "They start when you say so."
        Push { text: "Start"; kind: "primary"; pic: "build"; enabled: list.idle; onClicked: queue.start() }
        Push { text: "Clear"; kind: "soft"; onClicked: queue.clearWaiting() }
    }

    // ---- The list ----
    Section { text: "Tasks"; visible: rows.visible }
    Card {
        id: rows
        width: parent.width
        visible: queue.model.count > 0
        pad: 6

        Repeater {
            model: queue.model
            Tap {
                id: row
                required property var entry
                required property int index
                readonly property bool waits: entry.state === "waiting"
                readonly property bool over: ["ready", "copied", "done", "stopped", "failed", "skipped"].indexOf(entry.state) >= 0
                readonly property bool device: entry.kind !== undefined && entry.kind !== "build"
                readonly property bool now: entry.state === "running" || entry.state === "building" && backend.state === "building" && queue.building === entry.id
                readonly property string actionMode: waits ? "wait" : device && entry.state === "running" ? "stop" : ""

                width: parent.width
                implicitHeight: 64
                radius: 14
                live: waits || (over && !device && list.idle)
                text: entry.name + ", " + (device ? entry.doing + ", " : "") + list.stateWords(entry, now)
                onClicked: if (over && !device && list.idle) queue.openEntry(entry.id)
                Keys.onPressed: event => {
                    if (!(event.modifiers & Qt.AltModifier) || !waits)
                        return
                    if (event.key === Qt.Key_Up) { queue.moveUp(entry.id); event.accepted = true }
                    else if (event.key === Qt.Key_Down) { queue.moveDown(entry.id); event.accepted = true }
                }
                Keys.onDeletePressed: if (waits) queue.remove(entry.id)

                contentItem: Item {
                    Cover { id: art; x: 8; width: 46; height: 46; anchors.verticalCenter: parent.verticalCenter; visible: !row.device; picture: row.entry.cover; name: row.entry.name }
                    DevicePicture { x: 8; side: 46; anchors.verticalCenter: parent.verticalCenter; visible: row.device; name: row.entry.devicePicture || "phone" }
                    Column {
                        anchors.left: art.right
                        anchors.leftMargin: 14
                        anchors.right: end.left
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2
                        Words { width: parent.width; style: "label"; text: row.entry.name + (row.entry.version ? "  ·  " + row.entry.version : ""); elide: Text.ElideRight; wrapMode: Text.NoWrap }
                        Words {
                            width: parent.width
                            style: "small"
                            text: (row.device ? row.entry.doing + "  ·  " : "") + list.stateWords(row.entry, row.now)
                            color: row.entry.state === "failed" ? Look.danger : Look.text2
                            elide: Text.ElideRight
                            wrapMode: Text.NoWrap
                        }
                        Strip {
                            visible: row.now
                            width: parent.width
                            fraction: row.device ? (row.entry.progress && row.entry.progress.fraction || 0) : backend.progress.overall || 0
                            counted: row.device ? !!(row.entry.progress && row.entry.progress.words) : !backend.progress.stopping
                        }
                    }
                    Row {
                        id: end
                        anchors.right: parent.right
                        anchors.rightMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 4
                        Push {
                            visible: row.entry.state === "skipped" && row.entry.reason === "This version is not supported yet" && !!row.entry.game && row.entry.game.kind === "files"
                            text: "Add update or DLC"
                            kind: "tonal"
                            pic: "add"
                            implicitHeight: 38
                            enabled: list.idle
                            anchors.verticalCenter: parent.verticalCenter
                            onClicked: queue.addTo(row.entry.id)
                        }
                        Repeater {
                            model: row.actionMode === "wait" ? list.waitButtons : row.actionMode === "stop" ? list.stopButtons : []
                            Tap {
                                required property var modelData
                                implicitWidth: 38
                                implicitHeight: 38
                                radius: 19
                                text: modelData[0]
                                enabled: modelData[0] === "Remove" || modelData[0] === "Stop" || list.canMove(row.index, modelData[0] === "Move up" ? -1 : 1, list.modelRev)
                                opacity: enabled ? 1 : 0.35
                                onClicked: modelData[0] === "Stop" ? queue.stopTask(row.entry.id) : modelData[0] === "Remove" ? queue.remove(row.entry.id) : modelData[0] === "Move up" ? queue.moveUp(row.entry.id) : queue.moveDown(row.entry.id)
                                Tip {
                                    visible: parent.hovered
                                    delay: 500
                                    text: modelData[0] === "Remove" || modelData[0] === "Stop" ? parent.text : parent.text + " (Alt+" + (modelData[0] === "Move up" ? "Up" : "Down") + ")"
                                }
                                contentItem: Item { Pic { anchors.centerIn: parent; name: modelData[1]; size: 18; rotation: modelData[2]; ink: Look.text2 } }
                            }
                        }
                        Mark {
                            visible: !row.waits
                            anchors.verticalCenter: parent.verticalCenter
                            state_: row.entry.state === "building" || row.entry.state === "reading" || row.entry.state === "running" ? "now"
                                  : row.entry.state === "ready" || row.entry.state === "copied" || row.entry.state === "done" ? (row.entry.note && !row.device ? "warn" : "done")
                                  : row.entry.state === "failed" ? "bad" : "warn"
                        }
                        Pic { visible: row.over && !row.device && list.idle; name: "chevron-right"; size: 18; ink: Look.text2; anchors.verticalCenter: parent.verticalCenter }
                    }
                }
            }
        }
        Flow {
            width: parent.width
            padding: 8
            spacing: 10
            visible: list.showStart || list.showClear
            Push { id: start; visible: list.showStart; enabled: list.idle; text: "Start"; kind: "primary"; pic: "build"; onClicked: queue.start() }
            Push { id: clear; visible: list.showClear; text: "Clear finished"; kind: "soft"; onClicked: queue.clearFinished() }
        }
    }

    function canMove(index, by, _changes) {   // _changes: the binding runs again when a row's state changes
        const rows = queue.model, next = index + by
        return next >= 0 && next < rows.count && rowState(next) === "waiting"
    }
    function rowState(index) {
        return queue.model.data(queue.model.index(index, 0), Qt.UserRole + 1).state
    }
    function stateWords(e, now) {
        const device = e.kind !== undefined && e.kind !== "build"
        switch (e.state) {
        case "waiting": return e.reason || "Waiting"
        case "running": return e.reason || (e.progress && e.progress.words) || "Working"
        case "done": return e.note || "Done"
        case "reading": return "Reading the game files"
        case "building":
            if (!now) return "Starting"
            return backend.progress.stopping ? "Stopping" : (backend.progress.label || "Building") + "  ·  " + (backend.progress.percent || 0) + " %"
        case "ready": return e.note || (e.result && e.result.dryRun ? "Dry run finished" : "Ready")
        case "copied": return device ? e.note || "Copied" : "Copied to the phone"
        case "stopped": return "Stopped"
        case "failed": return device ? e.reason : "Failed: " + (e.reason || "the log says why")
        case "skipped": return device ? e.reason : "Skipped: " + e.reason
        }
        return ""
    }
}
