// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// Every test of a game's build kit, as the app's All tests: the game versions, the player's first, and under each a line for every GPU
// family with how far it got. A line folds out its GPUs, so hundreds of tests stay one screen.
Popup {
    id: sheet

    property var game: ({})
    readonly property var tests: game.tests || ({})
    property var turned: ({})   // {version/family: folded out or in by the user}

    function show(g) { game = g; turned = ({}); flick.contentY = 0; open() }

    objectName: "tests"
    anchors.centerIn: Overlay.overlay
    width: Math.min(600, (Overlay.overlay ? Overlay.overlay.width : 600) - 40)
    height: Math.min(implicitHeight, (Overlay.overlay ? Overlay.overlay.height : 600) - 60)
    padding: 24
    modal: true
    focus: true
    property Item returnFocus: null
    onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
    onClosed: if (returnFocus && returnFocus.visible && returnFocus.enabled) returnFocus.forceActiveFocus()
    Overlay.modal: Rectangle { color: "#8C000000" }
    background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
    enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
    onOpened: close_.forceActiveFocus()

    contentItem: Column {
        spacing: 12
        Column {
            id: testsHeader
            width: parent.width
            spacing: 2
            Words { width: parent.width; text: "Tests"; style: "heading"; Accessible.role: Accessible.Heading }
            Words { width: parent.width; text: sheet.game.name || ""; style: "small" }
        }
        Flickable {
            id: flick
            width: parent.width
            height: Math.min(contentHeight, Math.max(160, (Overlay.overlay ? Overlay.overlay.height : 600) - 60 - 2 * sheet.padding - testsHeader.height - testsFooter.height - close_.height - 36))
            contentHeight: all.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: Scroller {}
            Column {
                id: all
                width: flick.width
                spacing: 8
                Repeater {
                    model: sheet.tests.games || []
                    Column {
                        id: version
                        required property var modelData
                        width: all.width
                        spacing: 6
                        bottomPadding: 10
                        Item {
                            width: parent.width
                            height: 26
                            Words { anchors.verticalCenter: parent.verticalCenter; style: "label"; font.weight: Font.Bold; text: "Game version " + version.modelData.version + (version.modelData.mine ? ", yours" : "") }
                            Words { anchors.right: parent.right; anchors.rightMargin: 12; anchors.verticalCenter: parent.verticalCenter; style: "small"; font.weight: Font.Bold; text: version.modelData.word; color: Look.tone(version.modelData.tone) }
                        }
                        Repeater {
                            model: version.modelData.families
                            Column {
                                id: family
                                required property var modelData
                                readonly property string key: version.modelData.version + "/" + modelData.name
                                readonly property bool open: sheet.turned[key] === undefined ? modelData.open : sheet.turned[key]
                                width: version.width
                                Tap {
                                    width: parent.width
                                    implicitHeight: 44
                                    radius: 14
                                    fill: Look.tint
                                    text: family.modelData.name + ", " + family.modelData.tests + ", " + family.modelData.word + (family.open ? ". Shown" : ". Hidden")
                                    onClicked: { const t = Object.assign({}, sheet.turned); t[family.key] = !family.open; sheet.turned = t }
                                    contentItem: Item {
                                        Words { id: name; x: 14; anchors.verticalCenter: parent.verticalCenter; style: "label"; font.pixelSize: 14; text: family.modelData.name; Accessible.ignored: true }
                                        Words { anchors.left: name.right; anchors.leftMargin: 9; anchors.verticalCenter: parent.verticalCenter; style: "small"; text: family.modelData.tests; Accessible.ignored: true }
                                        Words { anchors.right: way.left; anchors.rightMargin: 8; anchors.verticalCenter: parent.verticalCenter; style: "small"; font.weight: Font.Bold; text: family.modelData.word; color: Look.tone(family.modelData.tone); Accessible.ignored: true }
                                        Pic { id: way; anchors.right: parent.right; anchors.rightMargin: 12; anchors.verticalCenter: parent.verticalCenter; name: "chevron-right"; size: 18; ink: Look.text2; rotation: family.open ? 90 : 0 }
                                    }
                                }
                                Repeater {
                                    model: family.open ? family.modelData.runs : []
                                    Item {
                                        id: run
                                        required property var modelData
                                        width: family.width
                                        implicitHeight: runWords.implicitHeight + 14
                                        Column {
                                            id: runWords
                                            x: 14
                                            anchors.right: runWord.left
                                            anchors.rightMargin: 12
                                            anchors.verticalCenter: parent.verticalCenter
                                            Words { width: parent.width; style: "small"; color: Look.text; text: run.modelData.where }
                                            Words { width: parent.width; visible: text !== ""; style: "small"; font.pixelSize: 12; text: run.modelData.when }
                                        }
                                        Words { id: runWord; anchors.right: parent.right; anchors.rightMargin: 38; anchors.verticalCenter: parent.verticalCenter; style: "small"; font.weight: Font.DemiBold; text: run.modelData.word; color: Look.tone(run.modelData.tone) }
                                    }
                                }
                            }
                        }
                        Words { visible: text !== ""; width: parent.width; leftPadding: 2; style: "small"; text: version.modelData.note }
                    }
                }
            }
        }
        Words { id: testsFooter; width: parent.width; style: "small"; text: "You played it? A session on the Devices tab has Report how it runs, which adds your device." }
        Push { id: close_; anchors.right: parent.right; text: "Close"; kind: "soft"; onClicked: sheet.close() }
    }
}
