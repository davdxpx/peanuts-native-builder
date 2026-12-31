// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// Report how it runs: one question, and the test report of a session is written for the form of peanuts-kits. The user sends it, the
// builder sends nothing.
Popup {
    id: sheet

    property var session: ({})
    property string serial: ""
    property string report: ""
    property string status: ""
    readonly property var answers: [["I can play it", "playable", "check"], ["I can play it, but something is wrong", "ingame", "info"],
                                    ["Only the menus or the opening", "menus", "layers"], ["It does not start, or it closes", "broken", "warning"]]

    function show(device, one) { serial = device; session = one; report = ""; status = ""; open() }

    objectName: "testReport"
    anchors.centerIn: Overlay.overlay
    width: Math.min(560, (Overlay.overlay ? Overlay.overlay.width : 560) - 40)
    height: Math.min(implicitHeight, Math.max(240, (Overlay.overlay ? Overlay.overlay.height : 640) - 64))
    padding: 24
    modal: true
    focus: true
    property Item returnFocus: null
    onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
    onClosed: if (returnFocus && returnFocus.visible && returnFocus.enabled) returnFocus.forceActiveFocus()
    Overlay.modal: Rectangle { color: "#8C000000" }
    background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
    onOpened: cancelOrBack.forceActiveFocus()

    contentItem: Column {
        spacing: 12
        Column {
            width: parent.width
            spacing: 2
            Words { width: parent.width; text: sheet.report === "" ? "How does it run?" : "Your test report"; style: "heading"; Accessible.role: Accessible.Heading }
            Words { width: parent.width; style: "small"; text: (sheet.session.name || "") + (sheet.session.words ? "  ·  " + sheet.session.words : "") }
        }
        Card {
            width: parent.width
            pad: 6
            visible: sheet.report === ""
            Repeater {
                model: sheet.answers
                Setting {
                    required property var modelData
                    pic: modelData[2]
                    title: modelData[0]
                    chevron: true
                    onChosen: { sheet.status = modelData[1]; sheet.report = backend.reports.testReport(sheet.serial + "/" + sheet.session.id, modelData[1]) }
                }
            }
        }
        Words {
            visible: sheet.report !== ""
            width: parent.width
            color: Look.text2
            text: "The form opens in your browser with this in it, and you send it there. Correct the driver if you changed it since. With the log of the run it counts as tested."
                  + (sheet.status === "playable" ? "" : " Please write what goes wrong.")
        }
        Rectangle {
            visible: sheet.report !== ""
            width: parent.width
            height: Math.min(words.implicitHeight + 24, Math.max(120, (Overlay.overlay ? Overlay.overlay.height : 640) - 320))
            radius: 14
            color: Look.bg
            clip: true
            Flickable {
                anchors.fill: parent
                anchors.margins: 12
                contentWidth: width
                contentHeight: words.implicitHeight
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: Scroller {}
                Text {
                    id: words
                    width: parent.width
                    text: sheet.report
                    textFormat: Text.PlainText
                    wrapMode: Text.WrapAnywhere
                    font.family: Look.mono
                    font.pixelSize: 12
                    lineHeight: 1.2
                    color: Look.text
                }
            }
        }
        Flow {
            width: parent.width
            spacing: 10
            layoutDirection: Qt.RightToLeft
            Push { visible: sheet.report !== ""; text: "Open the form"; kind: "primary"; pic: "external"; onClicked: { backend.reports.openForm(sheet.session.name, sheet.report); sheet.close() } }
            Push { visible: sheet.report !== ""; text: "Show the logs"; pic: "folder"; onClicked: backend.reports.openLogs(sheet.serial) }
            Push { id: cancelOrBack; text: sheet.report === "" ? "Cancel" : "Back"; kind: "soft"; onClicked: sheet.report === "" ? sheet.close() : sheet.report = "" }
        }
    }
}
