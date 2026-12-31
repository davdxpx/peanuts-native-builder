// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// Set up a device in one go: six steps in one sheet, each with a tick once it is done. The current step shows what it needs; steps 1 to 3
// run by themselves, the games and the saves wait for Next and Start, and then run as tasks on the list.
Popup {
    id: sheet

    readonly property var su: backend.setup
    readonly property var s: su.sheet
    readonly property int step: s.step || 0

    objectName: "setupSheet"
    anchors.centerIn: Overlay.overlay
    width: Math.min(760, (Overlay.overlay ? Overlay.overlay.width : 760) - 80)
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
        if (s.serial) su.close()
        if (returnFocus && returnFocus.visible && returnFocus.enabled)
            returnFocus.forceActiveFocus()
    }
    onOpened: closer.forceActiveFocus()

    Connections {
        target: backend.setup
        function onChanged() { sheet.s.serial ? sheet.open() : sheet.close() }
    }

    contentItem: Column {
        spacing: 14

        Words { id: setupTitle; width: parent.width; text: "Set up the " + (sheet.s.name || ""); style: "title"; Accessible.role: Accessible.Heading }

        Flickable {
            id: flick
            width: parent.width
            height: Math.min(contentHeight, Math.max(160, (Overlay.overlay ? Overlay.overlay.height : 600) - 60 - 2 * sheet.padding - setupTitle.height - setupFooter.height - 28))
            contentHeight: steps.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: Scroller {}

            Column {
                id: steps
                width: flick.width - 12
                spacing: 6

                Repeater {
                    model: sheet.s.steps || []
                    Column {
                        id: one
                        required property var modelData
                        readonly property bool here: modelData.n === sheet.step
                        width: steps.width
                        spacing: 10

                        Row {
                            width: parent.width
                            spacing: 14
                            topPadding: 4
                            bottomPadding: 4
                            Mark {
                                anchors.verticalCenter: parent.verticalCenter
                                size: 28
                                // a step that waits for the user shows an empty ring, one that works a turning one
                                state_: one.modelData.state === "now" && one.modelData.n >= 4 && one.modelData.n <= 5 && !sheet.s.busy ? "next" : one.modelData.state
                                Accessible.ignored: true
                            }
                            Column {
                                width: parent.width - 42
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 1
                                Words {
                                    width: parent.width
                                    text: one.modelData.n + ". " + one.modelData.title
                                    style: one.here ? "heading" : "label"
                                    color: one.modelData.state === "next" ? Look.text2 : Look.text
                                    Accessible.role: Accessible.Heading
                                }
                                Words {
                                    width: parent.width
                                    visible: text !== "" && one.modelData.state !== "bad"   // a step that stopped says why below
                                    text: one.modelData.words
                                    style: "small"
                                }
                            }
                        }

                        // 1: how to allow this PC
                        Card {
                            width: parent.width
                            pad: 6
                            visible: one.here && one.modelData.n === 1
                            Setting { live: false; pic: "info"; title: "Settings › About phone"; value: "Tap Build number seven times. Developer options are now on." }
                            Setting { live: false; pic: "settings"; title: "Settings › System › Developer options"; value: "Turn on USB debugging. On Xiaomi devices, also turn on Install via USB." }
                            Setting { live: false; pic: "share"; title: "Plug it into this PC"; value: "Allow USB debugging when the device asks, and tick Always allow from this computer." }
                        }

                        // 2 and 3: why a step stopped
                        Notice {
                            width: parent.width
                            visible: one.here && one.modelData.state === "bad"
                            title: sheet.s.bad || ""
                        }

                        // 3: what the app's first start asks
                        Card {
                            width: parent.width
                            pad: 6
                            visible: one.here && one.modelData.n === 3 && one.modelData.state === "now"
                            Repeater {
                                model: sheet.s.picks || []
                                Setting {
                                    required property string modelData
                                    required property int index
                                    live: false
                                    pic: index === 0 ? "storage" : "folder"
                                    title: (index + 1) + ". " + modelData
                                    value: index === 0 ? "Peanuts Native asks for it on its first start." : "Pick it, or make it, when the app asks where your games are."
                                }
                            }
                        }

                        // 4: a template or by hand, and the games that fit
                        Column {
                            width: parent.width
                            spacing: 10
                            visible: one.here && one.modelData.n === 4
                            Flow {
                                width: parent.width
                                spacing: 12
                                Choice {
                                    title: "Games from"
                                    choices: sheet.s.templates || []
                                    picked: sheet.s.template || ""
                                    enabled: !sheet.s.busy
                                    onPick: key => sheet.su.pick(key)
                                }
                                Words { objectName: "setupTop"; width: Math.min(implicitWidth, parent.width); height: Math.max(38, implicitHeight); verticalAlignment: Text.AlignVCenter; text: sheet.s.top || ""; style: "label"; color: Look.accent }
                            }
                            Repeater {
                                model: sheet.s.notes || []
                                Words { required property string modelData; width: parent.width; text: modelData; style: "small" }
                            }
                            Card {
                                width: parent.width
                                pad: 6
                                visible: (sheet.s.lines || []).length > 0
                                Repeater {
                                    model: sheet.s.lines || []
                                    TickLine { required property var modelData; line: modelData; onFlip: (key, on) => sheet.su.tick(key, on) }
                                }
                            }
                            Words {
                                width: parent.width
                                visible: !sheet.s.busy && (sheet.s.lines || []).length === 0
                                text: sheet.s.template ? "Nothing to bring from it." : "The PC has no games yet. Build one on the Build page first."
                                color: Look.text2
                            }
                        }

                        // 5: Bring my saves
                        Column {
                            width: parent.width
                            spacing: 10
                            visible: one.here && one.modelData.n === 5
                            Words { width: parent.width; visible: text !== ""; text: sheet.s.top || ""; style: "label"; color: Look.accent }
                            Card {
                                width: parent.width
                                pad: 6
                                visible: (sheet.s.saves || []).length > 0
                                Repeater {
                                    model: sheet.s.saves || []
                                    TickLine { required property var modelData; line: modelData; onFlip: (key, on) => sheet.su.tick(key, on) }
                                }
                            }
                            Words {
                                width: parent.width
                                visible: !sheet.s.busy && (sheet.s.saves || []).length === 0
                                text: "The PC has no backups of these games. They start fresh on the " + (sheet.s.name || "") + "."
                                color: Look.text2
                            }
                            Words {
                                width: parent.width
                                visible: (sheet.s.saves || []).length > 0
                                text: "A save the device has already is never replaced."
                                style: "small"
                            }
                        }
                    }
                }
            }
        }

        Flow {
            id: setupFooter
            width: parent.width
            topPadding: 6
            spacing: 10
            layoutDirection: Qt.RightToLeft
            Push {
                objectName: "setupNext"
                visible: sheet.step === 4 || sheet.step === 5
                text: sheet.step === 5 ? "Start" : "Next"
                kind: "primary"
                pic: sheet.step === 5 ? "build" : ""
                enabled: !sheet.s.busy
                onClicked: sheet.su.next()
            }
            Push { visible: !!sheet.s.bad; text: "Try again"; kind: "primary"; onClicked: sheet.su.retry() }
            Push { id: closer; text: sheet.step === 6 ? "Close" : "Cancel"; kind: sheet.step === 6 ? "primary" : "soft"; onClicked: sheet.su.close() }
        }
    }
}
