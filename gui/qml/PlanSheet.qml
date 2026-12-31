// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// Bring it up to date: the plan over the window. The top line sums up what is ticked; each game, the leftovers and the game files
// to move have a line with a tick. What removes anything names the device, the files and their size here, and is never asked again.
Popup {
    id: sheet

    readonly property var q: backend.upNext
    readonly property var p: q.planSheet
    readonly property var lines: p.lines || []
    readonly property bool several: lines.some(l => l.serial !== (lines[0] || {}).serial)

    signal started()

    objectName: "planSheet"
    anchors.centerIn: Overlay.overlay
    width: Math.min(720, (Overlay.overlay ? Overlay.overlay.width : 720) - 80)
    height: Math.min(implicitHeight, (Overlay.overlay ? Overlay.overlay.height : 600) - 60)
    padding: 28
    modal: true
    focus: true
    property Item returnFocus: null
    closePolicy: Popup.CloseOnEscape
    Overlay.modal: Rectangle { color: "#8C000000" }
    background: Rectangle { radius: 28; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
    onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
    onClosed: {
        if (p.busy !== undefined) q.closePlan()
        if (returnFocus && returnFocus.visible && returnFocus.enabled)
            returnFocus.forceActiveFocus()
    }
    onOpened: cancel.forceActiveFocus()

    Connections {
        target: backend.upNext
        function onPlanChanged() { sheet.p.busy !== undefined && !sheet.p.auto ? sheet.open() : sheet.close() }
    }

    contentItem: Column {
        spacing: 14

        Column {
            id: planHeader
            width: parent.width
            spacing: 14
            Words { width: parent.width; text: sheet.p.title || ""; style: "title"; Accessible.role: Accessible.Heading }
            Row {
                width: parent.width
                spacing: 10
                Mark { visible: !!sheet.p.busy; state_: "now"; size: 22; anchors.verticalCenter: parent.verticalCenter }
                Words { objectName: "planTop"; width: parent.width - (sheet.p.busy ? 32 : 0); text: sheet.p.top || ""; style: "heading"; color: Look.accent }
            }
            Repeater {
                model: sheet.p.notes || []
                Words { required property string modelData; width: parent.width; text: modelData; style: "small"; color: Look.danger }
            }
            Words {
                width: parent.width
                visible: !sheet.p.busy && sheet.lines.length === 0
                text: "Nothing to bring. Every game on it is ready."
                color: Look.text2
            }
        }

        Flickable {
            id: flick
            width: parent.width
            height: Math.min(contentHeight, Math.max(140, (Overlay.overlay ? Overlay.overlay.height : 600) - 60 - 2 * sheet.padding - planHeader.height - planFooter.height - 28))
            contentHeight: rows.implicitHeight
            clip: true
            visible: sheet.lines.length > 0
            ScrollBar.vertical: Scroller {}

            Card {
                id: rows
                width: flick.width
                pad: 6
                Repeater {
                    model: sheet.lines
                    Column {
                        id: one
                        required property var modelData
                        required property int index
                        readonly property var line: modelData
                        width: parent.width

                        // a device's name above its lines, when the plan is for several
                        Row {
                            visible: sheet.several && (one.index === 0 || sheet.lines[one.index - 1].serial !== one.line.serial)
                            x: 10
                            topPadding: one.index === 0 ? 4 : 14
                            bottomPadding: 4
                            spacing: 10
                            DevicePicture { side: 30; name: one.line.picture; anchors.verticalCenter: parent.verticalCenter }
                            Words { text: one.line.device; style: "label"; anchors.verticalCenter: parent.verticalCenter }
                        }
                        Tap {
                            id: tick
                            width: parent.width
                            implicitHeight: Math.max(58, words.implicitHeight + 18)
                            radius: 12
                            enabled: one.line.can
                            text: one.line.name + ", " + one.line.words
                            Accessible.role: Accessible.CheckBox
                            Accessible.checkable: true
                            Accessible.checked: one.line.ticked
                            onClicked: sheet.q.tick(one.line.key, !one.line.ticked)
                            contentItem: Item {
                                Rectangle {
                                    id: box
                                    x: 10
                                    width: 24
                                    height: 24
                                    radius: 7
                                    anchors.verticalCenter: parent.verticalCenter
                                    color: one.line.ticked ? Look.banana : "transparent"
                                    border.color: one.line.ticked ? Look.bananaDeep : Look.cardStroke
                                    border.width: 1.5
                                    opacity: one.line.can ? 1 : 0.4
                                    Pic { anchors.centerIn: parent; visible: one.line.ticked; name: "check"; size: 16; ink: Look.bananaInk }
                                }
                                Column {
                                    id: words
                                    anchors.left: box.right
                                    anchors.leftMargin: 14
                                    anchors.right: parent.right
                                    anchors.rightMargin: 10
                                    anchors.verticalCenter: parent.verticalCenter
                                    spacing: 2
                                    Words {
                                        width: parent.width
                                        style: "label"
                                        text: one.line.name + (one.line.version ? "  ·  " + one.line.version : "") + (one.line.kind !== "game" ? " on the " + one.line.device : "")
                                    }
                                    Words { width: parent.width; style: "small"; text: one.line.words; color: one.line.can ? Look.text2 : Look.danger }
                                    Repeater {   // what goes from the device, named before Start
                                        model: one.line.files || []
                                        Words {
                                            required property var modelData
                                            width: parent.width
                                            style: "small"
                                            text: (modelData.words ? modelData.words + "  ·  " : "") + modelData.path
                                            wrapMode: Text.WrapAnywhere
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Flow {
            id: planFooter
            width: parent.width
            topPadding: 6
            spacing: 10
            layoutDirection: Qt.RightToLeft
            Push {
                objectName: "planStart"
                text: "Start"
                kind: "primary"
                pic: "build"
                enabled: !sheet.p.busy && sheet.lines.some(l => l.ticked && l.can)
                onClicked: { sheet.q.startPlan(); sheet.started() }
            }
            Push { id: cancel; text: "Cancel"; kind: "soft"; onClicked: sheet.q.closePlan() }
        }
    }
}
