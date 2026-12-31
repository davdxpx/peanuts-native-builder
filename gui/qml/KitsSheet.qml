// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// The kit-download question (docs/plan/rust.md, Asking first): nothing is fetched before the user allows it. Shown while
// backend.kitsQuestion has words; the answer goes to backend.answerKits. The window adds it over its pages.
Item {
    anchors.fill: parent

    Popup {
        id: ask
        visible: backend.kitsQuestion !== ""
        anchors.centerIn: Overlay.overlay
        width: Math.min(460, parent.width - 48)
        padding: 24
        modal: true
        focus: true
        property Item returnFocus: null
        onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
        onClosed: if (returnFocus && returnFocus.visible && returnFocus.enabled) returnFocus.forceActiveFocus()
        closePolicy: Popup.NoAutoClose
        Overlay.modal: Rectangle { color: "#8C000000" }
        background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
        contentItem: Column {
            spacing: 10
            Words { width: parent.width; style: "heading"; text: "Allow kit downloads?" }
            Words { width: parent.width; style: "body"; color: Look.text2; text: backend.kitsQuestion }
            Row {
                topPadding: 10
                spacing: 10
                anchors.right: parent.right
                Push { text: "Not now"; kind: "soft"; onClicked: backend.answerKits(false) }
                Push { id: allow; text: "Allow"; kind: "primary"; onClicked: backend.answerKits(true) }
            }
        }
        onOpened: allow.forceActiveFocus()
    }
    Shortcut { sequence: "Escape"; enabled: ask.opened; onActivated: backend.answerKits(false) }
}
