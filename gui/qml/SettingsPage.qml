// Developed by @davdxpx
import QtQuick

AppPage {
    id: page

    signal keysWanted()
    signal outputWanted()
    signal watchWanted()

    Split {
        share: 0.6

        Section { text: "Look"; first: true }
        Card {
            width: parent.width
            pad: 6
            Setting {
                live: false
                pic: "sun"
                title: "Theme"
                value: backend.prefs.theme === "System" ? "Follows Windows." : "Always " + backend.prefs.theme.toLowerCase() + "."
                trailing: Segmented { width: 270; choices: ["System", "Light", "Dark"]; picked: backend.prefs.theme; onPick: choice => backend.setPref("theme", choice) }
            }
            Setting {
                live: false
                pic: "play"
                title: "Motion"
                value: backend.prefs.motion === "System" ? "Follows the animation setting of Windows." : "Fades and progress only. The peanuts stand still."
                trailing: Segmented { width: 270; choices: ["System", "Reduced"]; picked: backend.prefs.motion; onPick: choice => backend.setPref("motion", choice) }
            }
        }

        Section { text: "Devices" }
        Card {
            width: parent.width
            pad: 6
            Setting {
                live: false
                pic: "companion"
                title: "When a device connects"
                value: backend.prefs.onConnect === "Do nothing" ? "It shows up on the Devices tab, nothing more."
                     : backend.prefs.onConnect === "Bring it up to date without asking" ? "What its plan ticks starts by itself once the device is read."
                     : "A panel comes over the window and says what the device needs."
                trailing: Choice {
                    title: "When a device connects"
                    choices: ["Show what it needs", "Bring it up to date without asking", "Do nothing"].map(w => ({ "key": w, "label": w }))
                    picked: backend.prefs.onConnect
                    onPick: key => backend.setPref("onConnect", key)
                }
            }
            Toggle {
                pic: "copies"
                title: "Back up saves when a device connects"
                on: backend.prefs.backupSaves !== "off"
                onText: "The saves that changed are copied to this PC once the device is read, and again after a game is closed."
                offText: "A device's save is backed up only before another save is put on it."
                onFlipped: to => backend.setPref("backupSaves", to ? "on" : "off")
            }
            Toggle {
                pic: "terminal"
                title: "Show the device's live log"
                on: backend.prefs.liveLog === "on"
                onText: "While a device is connected, its view on the Devices tab shows what Peanuts Native and its game write, as it comes."
                offText: "For testers: what Peanuts Native and its game write on the device, as it comes."
                onFlipped: to => backend.setPref("liveLog", to ? "on" : "off")
            }
        }

        Section { text: "Saves" }
        Card {
            width: parent.width
            pad: 6
            Setting {
                live: false
                pic: "storage"
                title: "Save backups on this PC"
                value: backend.saves.summary.words || "Counting"
            }
            Setting {
                live: false
                pic: "layers"
                title: "What is kept"
                value: "Every backup of the last 7 days, then one a day up to 30 days, then one a month. Backups stay on this PC and are never uploaded."
            }
            Toggle {
                pic: "companion"
                title: "Offer to continue on another device"
                on: backend.prefs.continueSaves !== "off"
                onText: "When a device connects whose save of a game is older than another device's, the PC asks whether to put the newer one on it. It never puts a save without asking."
                offText: "The PC does not ask. Saves go on a device only from Devices › a device › Saves."
                onFlipped: to => backend.setPref("continueSaves", to ? "on" : "off")
            }
            Setting {
                live: false
                pic: "game"
                title: "Going back to a save"
                value: "Devices › a device › Saves next to a game. The device's own save is backed up before another one replaces it."
            }
        }

        Section { text: "Build" }
        Card {
            width: parent.width
            pad: 6
            Setting {
                live: false
                pic: "cores"
                title: "Shader workers"
                value: "How many shaders are made at the same time. Fewer leave more of the PC for other things."
                trailing: Choice {
                    title: "Shader workers"
                    choices: [{ "key": "", "label": "Automatic" }].concat(["2", "4", "6", "8", "12", "16"].map(n => ({ "key": n, "label": n })))
                    picked: backend.prefs.jobs
                    onPick: key => backend.setPref("jobs", key)
                }
            }
            Setting {
                pic: "key"
                title: "prod.keys"
                value: backend.keysFile || "Not chosen. Your own prod.keys open your game files."
                warn: !backend.keysFile
                chevron: true
                onChosen: page.keysWanted()
            }
            Setting {
                pic: "folder"
                title: "Save to"
                value: backend.prefs.output || "Beside the game file"
                chevron: true
                onChosen: page.outputWanted()
                trailing: Push { visible: backend.prefs.output !== ""; text: "Reset"; kind: "quiet"; implicitHeight: 38; onClicked: backend.setPref("output", "") }
            }
        }

        KitSettings { width: parent.width }

        Section { text: "Library" }
        WatchedFolders { width: parent.width; onAddWanted: page.watchWanted() }

        side: [
            Section { text: "Updates"; first: true },
            UpdateSettings { width: parent.width },
            Section { text: "About" },
            Card {
                width: parent.width
                pad: 6
                Setting {
                    live: false
                    pic: "build"
                    title: "Peanuts Native Builder " + backend.builderVersion
                    value: backend.version ? "Based on Peanuts Native " + backend.version + (backend.profiles.sha ? " (" + backend.profiles.sha + ")" : "") : ""
                }
                Setting { pic: "info"; title: "Builder releases"; value: "New versions of this builder."; chevron: true; onChosen: backend.open("releases") }
                Setting { pic: "link"; title: "Peanuts Native"; value: "The app, its guides and its supported games."; chevron: true; onChosen: backend.open("project") }
            }
        ]
    }
}
