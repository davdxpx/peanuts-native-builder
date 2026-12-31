// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// Tools › Storage: what the builder's own files take on disk, per game and per kind, and deleting them for good after asking.
Column {
    id: section

    property bool shown: false
    readonly property var store: backend.storage
    readonly property var sum: store.summary
    readonly property bool working: store.state === "counting" || store.state === "deleting"
    property bool caches: false
    property var asked: ({})   // what the confirmation names: paths, sizeText, items, imports

    signal libraryWanted()

    spacing: 12
    onShownChanged: if (shown) store.count()

    Section { text: "Storage" }
    Card {
        width: parent.width
        spacing: 12
        Item {
            width: parent.width
            height: Math.max(head.implicitHeight, free.implicitHeight)
            Column {
                id: head
                anchors.left: parent.left
                anchors.right: free.left
                anchors.rightMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                Words {
                    width: parent.width
                    style: "heading"
                    text: section.sum.total === undefined ? "Counting what the builder keeps" : section.sum.empty ? "The builder keeps nothing on disk" : "The builder uses " + section.sum.total
                }
                Words { width: parent.width; style: "small"; text: "Only files the builder made. Your game files and prod.keys are never touched." }
            }
            Push {
                id: free
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                kind: "primary"
                pic: "storage"
                readonly property real bytes: (section.sum.free || 0) + (section.caches ? section.sum.caches || 0 : 0)
                text: bytes > 0 ? "Free " + (section.caches ? section.sum.freeCachesText : section.sum.freeText) : "Nothing to free"
                visible: section.sum.total !== undefined
                enabled: !section.working && !section.store.blocked && bytes > 0
                onClicked: section.ask(section.store.plan(section.caches), section.caches ? "Work files, leftovers, logs and caches" : "Work files, leftovers and logs", false)
            }
        }
        Toggle {
            pic: "layers"
            title: "Also delete caches"
            on: section.caches
            onText: "The next build makes them again and takes longer."
            offText: "Shader libraries and the translator stay, so the next build is quicker."
            visible: (section.sum.caches || 0) > 0
            onFlipped: to => section.caches = to
        }
        Strip { width: parent.width; visible: section.working; counted: section.store.state === "deleting"; fraction: section.store.progress.fraction || 0 }
        Item {
            width: parent.width
            height: stop.implicitHeight
            visible: section.store.state === "deleting"
            Words {
                anchors.left: parent.left
                anchors.right: stop.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                style: "small"
                text: "Deleting " + (section.store.progress.name || "")
                wrapMode: Text.NoWrap
                elide: Text.ElideMiddle
            }
            Push { id: stop; anchors.right: parent.right; text: "Stop"; kind: "soft"; pic: "stop"; onClicked: section.store.stop() }
        }
        Notice {
            width: parent.width
            visible: section.store.blocked && section.store.state !== "deleting"
            bad: false
            title: "Nothing is deleted while a build runs"
            advice: "Deleting works again once the build has finished."
        }
        Row {
            readonly property var r: section.store.result
            width: parent.width
            spacing: 12
            visible: r.freedText !== undefined
            Mark { id: doneMark; state_: parent.r.error || (parent.r.skippedNames || []).length ? "warn" : "done" }
            Column {
                width: parent.width - doneMark.width - 12
                spacing: 2
                Words { width: parent.width; topPadding: 3; style: "label"; text: parent.parent.r.error ? "Deleting did not finish" : (parent.parent.r.stopped ? "Stopped. " : "") + "Freed " + (parent.parent.r.freedText || "") }
                Words {
                    readonly property var skipped: parent.parent.r.skippedNames || []
                    width: parent.width
                    style: "small"
                    visible: text !== ""
                    text: parent.parent.r.error || (skipped.length ? "Skipped, in use by another program: " + skipped.slice(0, 4).join(", ") + (skipped.length > 4 ? " and " + (skipped.length - 4) + " more" : "") : "")
                }
            }
        }
    }

    // ---- Per game ----
    Grid {
        width: parent.width
        columns: width >= 1100 ? 2 : 1
        columnSpacing: 12
        rowSpacing: 12
        Repeater {
            model: section.sum.games || []
            Card {
                required property var modelData
                width: (parent.width - (parent.columns - 1) * 12) / parent.columns
                pad: 10
                Item {
                    width: parent.width
                    height: 64
                    Cover { id: cover; x: 6; width: 48; height: 48; anchors.verticalCenter: parent.verticalCenter; picture: modelData.picture; name: modelData.name }
                    Column {
                        anchors.left: cover.right
                        anchors.leftMargin: 14
                        anchors.right: parent.right
                        anchors.rightMargin: 10
                        anchors.verticalCenter: parent.verticalCenter
                        Words { width: parent.width; style: "label"; font.pixelSize: 16; text: modelData.name; wrapMode: Text.NoWrap; elide: Text.ElideRight }
                        Words { width: parent.width; style: "small"; text: modelData.sizeText + " on disk" }
                    }
                }
                Repeater {
                    model: modelData.lines
                    LineRow {}
                }
            }
        }
    }

    // ---- Caches, leftovers, logs ----
    Repeater {
        model: section.sum.groups || []
        Card {
            required property var modelData
            width: section.width
            pad: 10
            Words { x: 10; height: 34; verticalAlignment: Text.AlignVCenter; style: "section"; text: modelData.title }
            Repeater {
                model: modelData.lines
                LineRow {}
            }
        }
    }

    component LineRow: Item {
        required property var modelData
        width: parent.width
        height: Math.max(56, words.implicitHeight + 16)
        Column {
            id: words
            anchors.left: parent.left
            anchors.leftMargin: 10
            anchors.right: size.left
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            Words {
                width: parent.width
                style: "label"
                wrapMode: Text.NoWrap
                elide: Text.ElideRight
                text: modelData.label + (modelData.name && (modelData.kind === "caches" || modelData.kind === "leftovers") ? " · " + modelData.name : "")
            }
            Words { width: parent.width; style: "small"; text: modelData.path; wrapMode: Text.NoWrap; elide: Text.ElideMiddle }
        }
        Words { id: size; anchors.right: action.left; anchors.rightMargin: 12; anchors.verticalCenter: parent.verticalCenter; style: "label"; color: Look.text2; text: modelData.sizeText; wrapMode: Text.NoWrap }
        Push {
            id: action
            anchors.right: parent.right
            anchors.rightMargin: 4
            anchors.verticalCenter: parent.verticalCenter
            implicitWidth: visible ? (modelData.deletable ? 112 : 136) : 0
            visible: modelData.kind !== "saves"   // kept by the rule in Settings › Saves, never deleted here
            kind: modelData.deletable ? "soft" : "quiet"
            text: modelData.deletable ? "Delete" : "In the Library"
            enabled: !modelData.deletable || (!section.working && !section.store.blocked)
            onClicked: modelData.deletable ? section.ask({ paths: modelData.paths, sizeText: modelData.sizeText, count: 1 }, modelData.label + (modelData.name ? " of " + modelData.name : ""), modelData.kind === "imports") : section.libraryWanted()
        }
    }

    function ask(plan, what, imports) {
        asked = Object.assign({}, plan, { what: what, imports: imports })
        confirm.open()
    }

    // ---- Asking first ----
    Popup {
        id: confirm
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: 460
        padding: 24
        modal: true
        focus: true
        property Item returnFocus: null
        onAboutToShow: returnFocus = contentItem && contentItem.Window.window ? contentItem.Window.window.activeFocusItem : null
        onClosed: if (returnFocus && returnFocus.visible && returnFocus.enabled) returnFocus.forceActiveFocus()
        Overlay.modal: Rectangle { color: "#8C000000" }
        background: Rectangle { radius: 24; color: Look.card; border.color: Look.cardStroke; border.width: 1 }
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
        contentItem: Column {
            spacing: 10
            Words { width: parent.width; text: "Delete " + (section.asked.sizeText || "") + " for good?"; style: "heading" }
            Words { width: parent.width; text: section.asked.what || ""; style: "label" }
            Words {
                width: parent.width
                style: "body"
                color: Look.text2
                text: (section.asked.imports ? "Building this game again then needs its original game files. " : "")
                      + "The files are deleted, not moved to the Recycle Bin, so this cannot be undone."
            }
            Row {
                topPadding: 10
                spacing: 10
                anchors.right: parent.right
                Push { text: "Delete for good"; kind: "danger"; onClicked: { confirm.close(); section.store.remove(section.asked.paths) } }
                Push { id: keep; text: "Keep"; kind: "primary"; onClicked: confirm.close() }
            }
        }
        onOpened: keep.forceActiveFocus()
    }
}
