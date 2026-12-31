// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// Over the whole window when a device connects: one row for each device that came, and what it needs.
Popup {
    id: panel

    readonly property var p: backend.hub.panel
    signal showWanted(string serial)

    anchors.centerIn: Overlay.overlay
    width: Math.min(560, (parent ? parent.width : 560) - 80)
    padding: 28
    modal: true
    focus: true
    property Item returnFocus: null
    Overlay.modal: Rectangle { color: "#8C000000" }
    background: Rectangle { radius: 28; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
    exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Look.snap } }
    onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
    onClosed: {
        backend.hub.closePanel()
        if (returnFocus && returnFocus.visible && returnFocus.enabled)
            returnFocus.forceActiveFocus()
    }
    onOpened: later.forceActiveFocus()

    Connections {
        target: backend.hub
        function onPanelChanged() { backend.hub.panel.open ? panel.open() : panel.close() }
    }
    Timer { interval: 4000; running: panel.opened && panel.p.quiet; onTriggered: panel.close() }   // nothing to do: it goes by itself

    contentItem: Column {
        spacing: 18
        Repeater {
            model: panel.p.rows || []
            Row {
                id: row
                required property var modelData
                width: parent.width
                spacing: 18
                DevicePicture { id: art; side: panel.p.rows.length > 1 ? 64 : 88; name: backend.hub.cards.find(c => c.serial === row.modelData.serial)?.picture || "phone" }
                Column {
                    width: parent.width - art.width - 18
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 6
                    Row {
                        width: parent.width
                        spacing: 10
                        Mark { visible: row.modelData.state === "looking"; state_: "now"; size: 22; anchors.verticalCenter: parent.verticalCenter }
                        Words { width: parent.width - (row.modelData.state === "looking" ? 32 : 0); text: row.modelData.words; style: "heading"; Accessible.role: Accessible.Heading }
                    }
                    Words { width: parent.width; visible: text !== ""; text: row.modelData.detail; style: "small" }
                    Repeater {
                        model: row.modelData.lines
                        Words { required property string modelData; width: parent.width; text: "· " + modelData }
                    }
                }
            }
        }
        Row {
            spacing: 10
            anchors.right: parent.right
            Push {
                text: (panel.p.rows || []).length > 1 ? "Show the devices" : "Show the device"
                kind: "soft"
                pic: "companion"
                onClicked: { panel.showWanted(panel.p.rows[0].serial); panel.close() }
            }
            Push {
                text: "Bring it up to date"
                kind: "primary"
                pic: "build"
                visible: (panel.p.rows || []).some(r => r.lines.length > 0)
                onClicked: { backend.upNext.bring(panel.p.rows.filter(r => r.lines.length > 0).map(r => r.serial)); panel.close() }
            }
            Push { id: later; text: "Later"; kind: "soft"; onClicked: panel.close() }
        }
    }
}
