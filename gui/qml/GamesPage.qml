// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic

// The games Peanuts Native builds (from the signed peanuts-kits feed), each with its .pnk build kit, and the update of the profiles.
AppPage {
    id: page

    readonly property var profiles: backend.profiles
    readonly property var found: {
        const word = find.text.trim().toLowerCase()
        return word ? profiles.games.filter(g => (g.name + " " + g.app).toLowerCase().includes(word)) : profiles.games
    }

    Item {
        width: parent.width
        height: 48
        Rectangle {
            anchors.left: parent.left
            anchors.right: update.left
            anchors.rightMargin: 12
            height: parent.height
            radius: Look.buttonRadius
            color: Look.tint
            border.color: find.activeFocus ? Look.accent : Look.cardStroke
            border.width: find.activeFocus ? 2.5 : 1

            Pic { id: lens; x: 15; name: "search"; size: 21; anchors.verticalCenter: parent.verticalCenter }
            TextField {
                id: find
                anchors.left: lens.right
                anchors.right: clear.left
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                leftPadding: 12
                placeholderText: "Find a game by name or title ID"
                placeholderTextColor: Look.text2
                color: Look.text
                selectionColor: Look.banana
                selectedTextColor: Look.bananaInk
                font.family: Look.sans
                font.pixelSize: 15
                background: null
                Accessible.name: "Find a game"
                Keys.onEscapePressed: text = ""
            }
            Tap {
                id: clear
                visible: find.text !== ""
                anchors.right: parent.right
                anchors.rightMargin: 4
                anchors.verticalCenter: parent.verticalCenter
                implicitWidth: 40
                implicitHeight: 40
                radius: 11
                text: "Clear"
                onClicked: { find.text = ""; find.forceActiveFocus() }
                contentItem: Item { Pic { name: "close"; size: 18; anchors.centerIn: parent } }
            }
        }
        Push {
            id: update
            anchors.right: parent.right
            height: parent.height
            text: "Update profiles"
            pic: "download"
            enabled: page.profiles.state !== "updating" && backend.state !== "building"
            onClicked: backend.updateProfiles()
        }
    }
    Shortcut { sequences: [StandardKey.Find]; enabled: page.shown; onActivated: find.forceActiveFocus() }

    Strip { width: parent.width; visible: page.profiles.state === "updating"; counted: false }
    // no kit index on this PC yet: the question is asked here, nothing is fetched before the answer
    Notice {
        width: parent.width
        visible: page.profiles.missing === true && page.profiles.state !== "updating" && page.profiles.message === ""
        bad: false
        title: backend.kits.allowed ? "Get the list of games" : "Allow kit downloads to see the games"
        advice: "The games Peanuts Native builds and their signed build kits come from peanuts-kits on GitHub. The packer and a game's kit are fetched when you build it. Nothing is fetched before you allow it."
        Push {
            text: backend.kits.allowed ? "Get the list" : "Allow kit downloads"
            kind: "primary"
            pic: "download"
            enabled: backend.state !== "building"
            onClicked: {
                if (!backend.kits.allowed)
                    backend.kits.allow(true)
                backend.updateProfiles()
            }
        }
    }
    Notice {
        width: parent.width
        visible: page.profiles.message !== ""
        title: page.profiles.message
        bad: page.profiles.state === "failed"
        Push { visible: page.profiles.state === "release"; text: "Open releases"; kind: "soft"; pic: "external"; onClicked: backend.open("releases") }
    }

    Card {
        id: table
        readonly property bool roomy: width > 740

        width: parent.width
        pad: 6
        visible: page.found.length > 0

        // the columns' names
        Item {
            width: parent.width
            height: 40
            Words {
                x: 61
                anchors.verticalCenter: parent.verticalCenter
                style: "section"
                text: page.found.length === page.profiles.games.length ? page.found.length + " games" : page.found.length + " of " + page.profiles.games.length + " games"
            }
            Words { x: parent.width - 600; visible: table.roomy; text: "Title ID"; style: "section"; anchors.verticalCenter: parent.verticalCenter }
            Words { x: parent.width - 420; text: "Versions"; style: "section"; anchors.verticalCenter: parent.verticalCenter }
            Words { x: parent.width - 250; text: "Build kit"; style: "section"; anchors.verticalCenter: parent.verticalCenter }
        }
        Rectangle { width: parent.width - 20; x: 10; height: 1; color: Look.cardStroke }

        ListView {
            id: list
            width: parent.width
            height: Math.min(contentHeight, Math.max(240, page.height - 190))
            clip: true
            model: page.found
            acceptedButtons: Qt.NoButton
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            ScrollBar.vertical: Scroller {}

            delegate: Item {
                required property var modelData
                width: list.width
                height: 54
                Rectangle {
                    id: tile
                    x: 10
                    width: 36
                    height: 36
                    radius: 11
                    color: Look.tint
                    anchors.verticalCenter: parent.verticalCenter
                    Words { anchors.centerIn: parent; style: "label"; font.weight: Font.ExtraBold; color: Look.accent; text: modelData.name.charAt(0).toUpperCase(); Accessible.ignored: true }
                }
                Words {
                    anchors.left: tile.right
                    anchors.leftMargin: 15
                    anchors.right: parent.right
                    anchors.rightMargin: table.roomy ? 620 : 440
                    anchors.verticalCenter: parent.verticalCenter
                    style: "label"
                    text: modelData.name
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight
                }
                Words {
                    x: list.width - 600
                    visible: table.roomy
                    anchors.verticalCenter: parent.verticalCenter
                    style: "small"
                    font.family: Look.mono
                    font.pixelSize: 12
                    text: modelData.app
                    wrapMode: Text.NoWrap
                }
                Words {
                    x: list.width - 420
                    width: 155
                    anchors.verticalCenter: parent.verticalCenter
                    style: "small"
                    color: Look.text
                    text: modelData.versions
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight
                }
                // the build kit: its size, and On this PC, update badge, newer app chip, or Get kit
                Row {
                    x: list.width - 250
                    visible: (modelData.kit || "") !== ""
                    spacing: 10
                    anchors.verticalCenter: parent.verticalCenter
                    Words { width: 56; style: "small"; text: modelData.kit || ""; anchors.verticalCenter: parent.verticalCenter; wrapMode: Text.NoWrap }
                    Chip { visible: modelData.here === true; pic: "check"; text: "On this PC"; anchors.verticalCenter: parent.verticalCenter }
                    Chip { visible: modelData.compatible === false; pic: "info"; text: modelData.badge || "Needs newer app"; anchors.verticalCenter: parent.verticalCenter }
                    Push {
                        visible: modelData.here !== true && modelData.compatible !== false
                        text: page.profiles.getting === modelData.app ? "Getting"
                            : (modelData.hasUpdate === true ? (modelData.badge || "Update") : "Get kit")
                        kind: "soft"
                        pic: "download"
                        implicitHeight: 38
                        enabled: !page.profiles.getting && page.profiles.state !== "updating" && backend.state !== "building"
                        Accessible.name: (modelData.hasUpdate === true ? "Update the build kit of " : "Get the build kit of ") + modelData.name
                        onClicked: backend.getKit(modelData.app)
                    }
                }
            }
        }
    }
    Words {
        visible: page.found.length > 0 && page.profiles.sha !== ""
        width: parent.width
        horizontalAlignment: Text.AlignRight
        rightPadding: 8
        style: "small"
        text: "Profiles as of " + page.profiles.sha
    }
    Words {
        visible: page.found.length === 0 && find.text !== ""
        width: parent.width
        topPadding: 30
        horizontalAlignment: Text.AlignHCenter
        style: "body"
        color: Look.text2
        text: "No profile matches. Update the profiles to see the newest games."
    }
}
