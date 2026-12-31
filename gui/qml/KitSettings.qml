// Developed by @davdxpx
import QtQuick
import QtQuick.Dialogs

// Settings › Kits (docs/plan/rust.md, Asking first): whether kits may be fetched, the packer kit, every build kit on this PC with
// its notes and Remove, and Import kits. Removing a kit never touches a pack that was built with it.
Column {
    id: kits

    readonly property var k: backend.kits

    spacing: 12

    Section { text: "Kits" }
    KitDownloads { width: parent.width }
    Card {
        width: parent.width
        pad: 6

        Toggle {
            pic: "download"
            title: "Allow kit downloads"
            on: kits.k.allowed
            onText: "The list of games, build kits from peanuts-kits, and the packer are fetched from GitHub when they are needed."
            offText: kits.k.asked ? "Nothing is fetched. Builds use the kits on this PC, or kits you import." : "Asked the first time the list of games or a kit is needed. Nothing is fetched before that."
            onFlipped: to => kits.k.allow(to)
        }
        Setting {
            live: false
            pic: "build"
            title: "Packer"
            value: kits.k.packer
            trailing: Push {
                visible: kits.k.packerMissing && !(kits.k.work.items || {}).packer
                text: "Get it now"
                kind: "soft"
                pic: "download"
                implicitHeight: 38
                enabled: backend.state !== "building"
                onClicked: kits.k.packerNow()
            }
        }
        Setting {
            live: false
            pic: "download"
            title: "Kit feed"
            value: kits.k.feedStatus
        }
        Setting {
            visible: kits.k.trustStatus !== ""
            live: false
            pic: "info"
            title: "Trust keys"
            value: kits.k.trustStatus
        }
        Setting {
            visible: kits.k.updateNeeded
            live: false
            sub: true
            warn: true
            pic: "update"
            title: "A builder update is needed for newer games"
            value: "A newer packer needs a newer builder. Look for updates in Updates."
        }
        Setting {
            visible: kits.k.refused !== ""
            live: false
            sub: true
            warn: true
            pic: "update"
            title: "Newer packers were not taken"
            value: kits.k.refused
        }
        Setting {
            live: false
            pic: "layers"
            title: "Build kits"
            value: kits.k.list.length === 0 ? "None yet. A game's kit comes before its first build, or get it on the Games page."
                 : (kits.k.list.length === 1 ? "1 kit, " : kits.k.list.length + " kits, ") + kits.k.size + ". Removing a kit never touches a pack you built."
            trailing: Push { text: "Import kits"; kind: "soft"; pic: "folder"; implicitHeight: 38; enabled: backend.state !== "building" && backend.profiles.state !== "updating"; onClicked: picker.open() }
        }
        Repeater {
            model: kits.k.list
            Setting {
                id: row
                required property var modelData
                live: false
                sub: true
                pic: "game"
                title: modelData.name
                value: modelData.words
                trailing: Push {
                    text: "Remove"
                    kind: "quiet"
                    implicitHeight: 38
                    Accessible.name: "Remove the kit of " + row.modelData.name
                    enabled: backend.state !== "building" && backend.profiles.state !== "updating"
                    onClicked: kits.k.remove(row.modelData.titleId)
                }
            }
        }
    }

    FileDialog {
        id: picker
        title: "Choose kit files"
        fileMode: FileDialog.OpenFiles
        nameFilters: ["Build kits (*.pnk)", "All files (*)"]
        onAccepted: kits.k.importKits(selectedFiles)
    }
}
