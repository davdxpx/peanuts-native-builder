// Developed by @davdxpx
import QtQuick

// What the builder needs on this PC, each with its state. Checked when the page is opened the first time.
AppPage {
    id: page

    readonly property var tools: backend.tools
    // a packer kit not fetched yet (later) is no fault: it comes before the first build
    readonly property var broken: tools.rows.filter(r => !r.ok && !r.later && r.name !== "Phone connection (adb)")

    signal libraryWanted()

    onShownChanged: if (shown && tools.state === "") backend.checkTools()

    Item {
        width: parent.width
        height: Math.max(48, wordsCol.implicitHeight)
        Column {
            id: wordsCol
            anchors.left: parent.left
            anchors.right: again.left
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            Words {
                width: parent.width
                style: "heading"
                text: page.tools.state !== "done" ? "Checking the tools" : page.broken.length === 0 ? "Everything is in place" : page.broken.length === 1 ? "One tool needs attention" : page.broken.length + " tools need attention"
            }
            Words { width: parent.width; style: "small"; text: "Everything comes with the builder or as a kit it fetches. Nothing has to be installed." }
        }
        Push {
            id: again
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: "Check again"
            pic: "update"
            enabled: page.tools.state === "done"
            onClicked: backend.checkTools()
        }
    }
    Strip { width: parent.width; visible: page.tools.state === "checking"; counted: false }
    Notice {
        width: parent.width
        visible: page.tools.state === "done" && page.broken.length > 0
        title: "Extract the full archive again, or install the latest release"
        advice: "A part of the builder is missing or does not start."
        Push { text: "Open releases"; kind: "soft"; pic: "external"; onClicked: backend.open("releases") }
    }
    Card {
        width: parent.width
        pad: 6
        visible: page.tools.rows.length > 0
        Repeater {
            model: page.tools.rows
            Item {
                required property var modelData
                width: parent.width
                height: Math.max(56, words.implicitHeight + 16)
                Mark { id: mark; x: 14; size: 26; anchors.verticalCenter: parent.verticalCenter; state_: modelData.ok ? "done" : modelData.later ? "next" : modelData.name === "Phone connection (adb)" ? "warn" : "bad" }
                Column {
                    id: words
                    anchors.left: mark.right
                    anchors.leftMargin: 18
                    anchors.right: parent.right
                    anchors.rightMargin: 14
                    anchors.verticalCenter: parent.verticalCenter
                    Words { width: parent.width; style: "label"; text: modelData.name }
                    Words { width: parent.width; style: "small"; text: modelData.detail; visible: text !== ""; wrapMode: Text.WrapAnywhere; maximumLineCount: 2; elide: Text.ElideRight }
                }
            }
        }
    }
    StorageSection { width: parent.width; shown: page.shown; onLibraryWanted: page.libraryWanted() }
}
