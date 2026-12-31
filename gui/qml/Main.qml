// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import QtQuick.Window

Window {
    id: window

    property string page: "build"
    readonly property bool building: backend.state === "building"
    readonly property bool libraryBusy: backend.library.busy !== ""
    readonly property bool busyExport: backend.busy === "export"
    readonly property bool busyCheck: backend.busy === "check"
    readonly property bool busyKits: backend.kits.work.busy === true
    readonly property bool busyStorage: backend.storage.state === "deleting"
    readonly property bool busySaves: backend.saves.busy !== ""
    readonly property bool busyMoves: !!backend.library.moves.state.busy
    readonly property bool busyUpdate: backend.updates.state === "downloading" || backend.updates.state === "unpacking"
    readonly property int waiting: backend.upNext.waiting
    property size normal: Qt.size(width, height)   // the size it has when it is not maximized, kept for the next start

    function hasModal() {
        if (!Overlay.overlay)
            return false
        for (let i = 0; i < Overlay.overlay.children.length; i++) {
            const c = Overlay.overlay.children[i]
            if (c && c.visible && c !== note)
                return true
        }
        return false
    }

    // the last size is taken once at the start, never bound: the window keeps the size it is given while it is open
    width: 1280
    height: 840
    minimumWidth: 900
    minimumHeight: 600
    visible: true
    color: Look.bg
    title: building ? backend.progress.percent + " % " + backend.game.name : "Peanuts Native Builder"

    Component.onCompleted: {
        const saved = (backend.prefs.window || "").split(",").map(Number)
        const fits = saved.length === 3 && saved[0] >= minimumWidth && saved[1] >= minimumHeight
        width = Math.min(fits ? saved[0] : 1280, Screen.desktopAvailableWidth - 40)
        height = Math.min(fits ? saved[1] : 840, Screen.desktopAvailableHeight - 60)
        normal = Qt.size(width, height)
        if (saved[2] === 1)
            showMaximized()
    }
    onWidthChanged: if (visibility === Window.Windowed) normal = Qt.size(width, height)
    onHeightChanged: if (visibility === Window.Windowed) normal = Qt.size(width, height)

    onClosing: close => {
        if (building || backend.upNext.isRunning || libraryBusy || busyExport || busyCheck || busyKits || busyStorage || busySaves || busyMoves || busyUpdate) {
            close.accepted = false
            leave.open()
            return
        }
        backend.setPref("window", Math.round(normal.width) + "," + Math.round(normal.height) + "," + (visibility === Window.Maximized ? 1 : 0))
    }

    Backdrop { anchors.fill: parent }

    TopBar {
        id: bar
        width: parent.width
        z: 1
        page: window.page
        onPick: next => window.page = next
    }

    // ---- The pages ----
    Item {
        id: pages
        anchors.top: bar.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom

        BuildPage {
            objectName: "build"
            anchors.fill: parent
            shown: window.page === "build"
            onFilesWanted: files.open()
            onFolderWanted: folder.open()
            onKeysWanted: keys.open()
            onOutputWanted: output.open()
            onExportWanted: exportTo.open()
            onStorageWanted: window.page = "tools"
            onKitWanted: app => { window.page = "games"; gamesPage.show(app) }
        }
        LibraryPage {
            id: libraryPage
            objectName: "library"
            anchors.fill: parent
            shown: window.page === "library"
            onBuildWanted: window.page = "build"
            onFilesWanted: { window.page = "build"; files.open() }
            onKitWanted: app => { window.page = "games"; gamesPage.show(app) }
        }
        DevicesPage { id: devicesPage; objectName: "devices"; anchors.fill: parent; shown: window.page === "devices" }
        GamesPage {
            id: gamesPage
            objectName: "games"
            anchors.fill: parent
            shown: window.page === "games"
            onAgainWanted: pack => { window.page = "library"; libraryPage.picked = pack; libraryPage.again(pack) }
            onLibraryWanted: pack => { window.page = "library"; libraryPage.show(pack) }
        }
        ToolsPage { anchors.fill: parent; shown: window.page === "tools"; onLibraryWanted: window.page = "library" }
        SettingsPage {
            anchors.fill: parent
            shown: window.page === "settings"
            onKeysWanted: keys.open()
            onOutputWanted: output.open()
            onWatchWanted: watchFolder.open()
        }
    }

    // ---- Files dropped anywhere on the window ----
    DropArea {
        id: drop
        anchors.fill: parent
        enabled: !window.hasModal()
        keys: ["text/uri-list"]
        onDropped: event => {
            if (event.urls.some(u => {
                const s = u.toString().toLowerCase()
                return s.startsWith("file://") && !s.endsWith(".keys")
            }))
                window.page = "build"
            backend.addFiles(event.urls)
        }
    }
    Rectangle {
        anchors.fill: pages
        anchors.margins: 20
        radius: 24
        color: Look.card
        border.color: Look.accent
        border.width: 2.5
        opacity: drop.containsDrag ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Look.enter } }
        Column {
            anchors.centerIn: parent
            spacing: 18
            Nut { width: 148; height: 148; open: drop.containsDrag ? 0.8 : 0; anchors.horizontalCenter: parent.horizontalCenter }
            Words { text: "Drop to add"; style: "name"; anchors.horizontalCenter: parent.horizontalCenter }
        }
    }

    // ---- A short word about what happened ----
    Rectangle {
        id: note
        parent: Overlay.overlay
        z: 100
        anchors.horizontalCenter: parent ? parent.horizontalCenter : undefined
        anchors.bottom: parent ? parent.bottom : undefined
        anchors.bottomMargin: 24
        width: Math.min(noteText.implicitWidth + 40, window.width - 48)
        height: 44
        radius: 22
        color: Look.text
        opacity: 0
        visible: opacity > 0
        Words { id: noteText; anchors.centerIn: parent; width: parent.width - 40; horizontalAlignment: Text.AlignHCenter; style: "label"; font.pixelSize: 14; color: Look.bg; wrapMode: Text.NoWrap; elide: Text.ElideRight }
        Behavior on opacity { NumberAnimation { duration: Look.enter } }
        Timer { id: noteTimer; interval: 2600; onTriggered: note.opacity = 0 }
    }
    Connections {
        target: backend
        function onToast(text) { noteText.text = text; note.opacity = 1; noteTimer.restart() }
        function onFinished() { if (backend.state === "done" || backend.state === "failed") note.opacity = 0 }
        function onMoreWanted() { window.page = "build"; more.open() }
    }

    // ---- A device came ----
    DevicePanel { onShowWanted: serial => { window.page = "devices"; devicesPage.show(serial) } }

    // ---- Bring it up to date: the plan, then the Tasks list on the Build page ----
    PlanSheet { onStarted: window.page = "build" }

    // ---- Set up a device in one go ----
    SetupSheet {}

    // ---- Continue a game on another device: asked once a device settled, nothing is put without a yes ----
    ContinueSheet {}

    // ---- Closing over a build ----
    Popup {
        id: leave
        anchors.centerIn: Overlay.overlay
        width: 420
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
            Words {
                width: parent.width
                style: "heading"
                text: {
                    if (window.building || backend.upNext.isRunning)
                        return (window.building ? "A build runs" : "Tasks run") + (window.waiting > 0 ? " and " + (window.waiting === 1 ? "1 task waits" : window.waiting + " tasks wait") : "") + ". Stop and close?"
                    if (backend.library.busy === "copy" || window.busyMoves || window.busySaves)
                        return "Copying files. Stop and close?"
                    if (window.busyKits || window.busyUpdate)
                        return "Downloading files. Stop and close?"
                    if (window.busyStorage)
                        return "Deleting files. Stop and close?"
                    if (window.busyCheck)
                        return "Checking game files. Stop and close?"
                    return "Exporting files. Stop and close?"
                }
            }
            Words {
                width: parent.width
                style: "body"
                color: Look.text2
                text: {
                    if (window.building || backend.upNext.isRunning)
                        return "Finished parts are kept. The next build goes on from there." + (window.waiting > 0 ? " The tasks that wait are still on the list next time." : "")
                    if (backend.library.busy === "copy")
                        return "What is already on the device stays and the next copy goes on from there."
                    if (window.busySaves)
                        return "Wait for the save transfer to finish so the device keeps a complete save."
                    if (window.busyKits || window.busyUpdate)
                        return "The download stops and can be started again next time."
                    if (window.busyStorage)
                        return "Some files may remain on disk until you delete them again."
                    if (window.busyCheck)
                        return "Your game files are only read and stay unchanged."
                    return "The export may be incomplete if you close now."
                }
            }
            Row {
                topPadding: 10
                spacing: 10
                anchors.right: parent.right
                Push {
                    text: !window.building && !backend.upNext.isRunning && backend.library.busy !== "copy" && !window.busyMoves && !window.busyKits && !window.busyUpdate && !window.busyStorage && !window.busyCheck && (window.busySaves || window.busyExport || backend.library.busy === "export")
                        ? "Close anyway"
                        : "Stop and close"
                    kind: "danger"
                    onClicked: { backend.stopNow(); Qt.quit() }
                }
                Push {
                    id: stay
                    text: {
                        if (window.building || backend.upNext.isRunning)
                            return "Keep building"
                        if (backend.library.busy === "copy" || window.busyMoves || window.busySaves)
                            return "Keep copying"
                        if (window.busyKits || window.busyUpdate)
                            return "Keep downloading"
                        if (window.busyStorage)
                            return "Keep deleting"
                        if (window.busyCheck)
                            return "Keep checking"
                        return "Keep exporting"
                    }
                    kind: "primary"
                    onClicked: leave.close()
                }
            }
        }
        onOpened: stay.forceActiveFocus()
    }

    // ---- Move to the PC: game files from a device, removed there only once the PC's copy checked out ----
    Popup {
        id: moved
        readonly property var move: backend.library.moves.state
        visible: !!move.question
        anchors.centerIn: Overlay.overlay
        width: Math.min(500, window.width - 48)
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
            Words { width: parent.width; style: "heading"; text: moved.move.question || "" }
            Words { width: parent.width; style: "body"; color: Look.text2; text: moved.move.detail || "" }
            Flow {
                width: parent.width
                topPadding: 10
                spacing: 10
                layoutDirection: Qt.RightToLeft
                Push { text: "Remove from " + (moved.move.name || "the device"); kind: "danger"; onClicked: backend.library.moves.answer(true) }
                Push { id: keepThem; text: "Keep them there"; kind: "primary"; onClicked: backend.library.moves.answer(false) }
            }
        }
        onOpened: keepThem.forceActiveFocus()
    }

    // ---- Pickers ----
    FileDialog {
        id: files
        title: "Choose game files"
        fileMode: FileDialog.OpenFiles
        nameFilters: ["Game files (*.nsp *.xci *.nsz *.xcz *.nup)", "All files (*)"]
        onAccepted: backend.addFiles(selectedFiles)
    }
    FileDialog {
        id: more
        title: "Choose the update or DLC of " + (backend.game.name || "the game")
        fileMode: FileDialog.OpenFiles
        nameFilters: ["Game files (*.nsp *.xci *.nsz *.xcz)", "All files (*)"]
        currentFolder: backend.game.baseFolder || ""
        onAccepted: backend.addMore(selectedFiles)
    }
    FolderDialog { id: folder; title: "Choose a folder with game files, or a dump folder"; onAccepted: backend.addFiles([selectedFolder]) }
    FileDialog { id: keys; title: "Choose prod.keys"; nameFilters: ["Keys (*.keys)", "All files (*)"]; onAccepted: backend.chooseKeys(selectedFile) }
    FolderDialog { id: output; title: "Choose where the game file and its pack are saved"; onAccepted: backend.chooseOutput(selectedFolder) }
    FolderDialog { id: exportTo; title: "Choose a folder on the phone, an SD card or this PC"; onAccepted: backend.exportTo(selectedFolder) }
    FolderDialog { id: watchFolder; title: "Choose a folder to watch for game files"; onAccepted: backend.watched.addFolder(selectedFolder) }

    Shortcut { sequence: "Escape"; enabled: moved.opened; onActivated: backend.library.moves.answer(false) }
    Shortcut { sequences: [StandardKey.Open]; onActivated: if (!window.hasModal()) { window.page = "build"; files.open() } }
}
