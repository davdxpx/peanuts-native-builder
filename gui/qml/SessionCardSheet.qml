// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import QtQuick.Window

// The session card over the window: the app's own card of one session, to save or copy as a picture.
Popup {
    id: sheet

    property var session: ({})
    property string serial: ""
    readonly property string key: serial + "/" + (session.id || "")

    function show(device, one) { serial = device; session = one; open() }

    objectName: "sessionCard"
    anchors.centerIn: Overlay.overlay
    width: Math.min(704, (parent ? parent.width : 704) - 40)
    padding: 24
    modal: true
    focus: true
    property Item returnFocus: null
    onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
    onClosed: if (returnFocus && returnFocus.visible && returnFocus.enabled) returnFocus.forceActiveFocus()
    Overlay.modal: Rectangle { color: "#8C000000" }
    background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
    onOpened: copy.forceActiveFocus()

    contentItem: Column {
        spacing: 14
        Words { width: parent.width; text: "Session card"; style: "heading"; Accessible.role: Accessible.Heading }
        Image {
            width: parent.width
            height: width * 688 / 1310
            sourceSize.width: Math.round(width * Screen.devicePixelRatio)
            source: sheet.opened || sheet.visible ? "image://session/" + sheet.key + "/" + (names.on ? 1 : 0) : ""
            cache: false
            Accessible.role: Accessible.Graphic
            Accessible.name: "The session card: " + (sheet.session.played || "") + " in " + (sheet.session.name || "") + ", " + (sheet.session.average || "") + " fps on average"
        }
        Item {
            width: parent.width
            height: Math.max(names.implicitHeight, buttons.implicitHeight)
            Toggle {
                id: names
                on: true
                width: parent.width - buttons.width - 12
                pic: "companion"
                title: "Show my device"
                onFlipped: to => on = to
            }
            Row {
                id: buttons
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 10
                Push { text: "Close"; kind: "soft"; onClicked: sheet.close() }
                Push { text: "Save"; pic: "download"; Accessible.name: "Save picture"; onClicked: file.open() }
                Push { id: copy; text: "Copy"; kind: "primary"; pic: "copies"; Accessible.name: "Copy picture"; onClicked: backend.reports.putCard(sheet.key, names.on, "") }
            }
        }
    }

    FileDialog {
        id: file
        title: "Save the session card"
        fileMode: FileDialog.SaveFile
        defaultSuffix: "png"
        nameFilters: ["Pictures (*.png)"]
        onAccepted: backend.reports.putCard(sheet.key, names.on, selectedFile)
    }
}
