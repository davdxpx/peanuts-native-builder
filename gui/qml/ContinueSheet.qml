// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// Continue a game on another device (saves.md, 1.3): a device settled whose save of a game is older than another device's. One device
// moved on: a yes puts the newer save on it. Both moved on: the user picks which one goes on it. Any other answer puts nothing.
Popup {
    id: sheet

    readonly property var q: backend.saves.offer
    property string chosen: ""

    objectName: "continue"
    anchors.centerIn: Overlay.overlay
    width: Math.min(560, (parent ? parent.width : 560) - 40)
    padding: 24
    modal: true
    focus: true
    property Item returnFocus: null
    onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
    onClosed: {
        if (sheet.q.title) backend.saves.carryOn("")   // Escape: Not now
        if (returnFocus && returnFocus.visible && returnFocus.enabled) returnFocus.forceActiveFocus()
    }
    closePolicy: Popup.CloseOnEscape
    Overlay.modal: Rectangle { color: "#8C000000" }
    background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
    onOpened: notNow.forceActiveFocus()

    property string shownFor: ""
    function follow() {
        const key = q.title ? q.serial + "/" + q.title_id + "/" + q.theirs : ""
        if (key === shownFor)
            return
        shownFor = key
        chosen = q.kind === "one" ? q.theirs : ""
        key ? open() : close()
    }
    Component.onCompleted: follow()
    Connections {
        target: backend.saves
        function onChanged() { sheet.follow() }
    }

    contentItem: Column {
        spacing: 10
        Words { width: parent.width; text: sheet.q.title || ""; style: "heading"; Accessible.role: Accessible.Heading }
        Words { width: parent.width; color: Look.text2; text: sheet.q.detail || "" }
        Card {
            width: parent.width
            pad: 6
            visible: (sheet.q.rows || []).length > 0
            Repeater {
                model: sheet.q.rows || []
                Setting {
                    required property var modelData
                    pic: sheet.chosen === modelData.id ? "check" : "copies"
                    fill: sheet.chosen === modelData.id ? Look.tint : "transparent"
                    title: modelData.title
                    value: modelData.value
                    Accessible.role: Accessible.RadioButton
                    Accessible.checked: sheet.chosen === modelData.id
                    onChosen: sheet.chosen = modelData.id
                }
            }
        }
        Row {
            topPadding: 10
            spacing: 10
            anchors.right: parent.right
            Push { id: notNow; text: "Not now"; kind: "soft"; onClicked: backend.saves.carryOn("") }
            Push {
                text: sheet.q.kind === "one" ? "Continue"
                    : sheet.chosen !== "" && sheet.chosen !== sheet.q.theirs ? "Keep the " + (sheet.q.name || "") + "'s own"
                    : "Put it on the " + (sheet.q.name || "")
                kind: "primary"
                enabled: sheet.chosen !== "" && backend.saves.busy === ""
                onClicked: backend.saves.carryOn(sheet.chosen)
            }
        }
    }
}
