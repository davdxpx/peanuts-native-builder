// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// The window's bar: the app's mark and name, the pages as the app's tabs, and a running build when another page is open.
Rectangle {
    id: bar

    property string page: "build"
    property bool started: false   // the first tab's line is there at once
    signal pick(string page)

    Component.onCompleted: started = true

    height: 64
    color: Look.bg

    Row {
        id: brand
        x: Look.gutter
        height: parent.height
        spacing: 12
        Image {
            width: 36
            height: 36
            anchors.verticalCenter: parent.verticalCenter
            sourceSize: Qt.size(Math.round(36 * Screen.devicePixelRatio), Math.round(36 * Screen.devicePixelRatio))
            source: "image://art/mark"
        }
        Column {
            anchors.verticalCenter: parent.verticalCenter
            Words { text: "Peanuts Native Builder"; style: "heading"; font.pixelSize: 17; wrapMode: Text.NoWrap }
            // the builder's own version; the Peanuts Native version its scripts and profiles are from in the tooltip
            Words {
                visible: text !== ""
                text: backend.builderVersion
                style: "chip"
                font.pixelSize: 11
                font.weight: Font.Bold
                color: Look.accent
                wrapMode: Text.NoWrap
                Accessible.name: "Version " + text + (backend.version ? ", based on Peanuts Native " + backend.version : "")
                HoverHandler { id: chipHover }
                Tip {
                    visible: chipHover.hovered && backend.version !== ""
                    delay: 500
                    text: "Based on Peanuts Native " + backend.version
                }
            }
        }
    }

    Row {
        id: tabs
        anchors.left: brand.right
        anchors.leftMargin: bar.width < 1100 ? 16 : 40
        height: parent.height
        Repeater {
            model: [["build", "Build"], ["library", "Library"], ["devices", "Devices"], ["games", "Games"], ["tools", "Tools"], ["settings", "Settings"]]
            Tap {
                id: tab
                required property var modelData
                required property int index
                readonly property bool on: bar.page === modelData[0]
                height: bar.height
                implicitWidth: label.implicitWidth + (bar.width < 1040 ? 20 : 32)
                radius: 10
                dips: false
                text: modelData[1]
                Accessible.role: Accessible.PageTab
                Accessible.selected: on
                onClicked: bar.pick(modelData[0])
                Shortcut { sequence: "Ctrl+" + (tab.index + 1); onActivated: if (!window.hasModal()) bar.pick(tab.modelData[0]) }
                background: Item {
                    Rectangle {
                        anchors.fill: parent
                        anchors.topMargin: 12
                        anchors.bottomMargin: 12
                        radius: 10
                        color: tab.down ? Look.press : Look.hover
                        opacity: tab.hovered && !tab.on ? 1 : 0
                        Behavior on opacity { NumberAnimation { duration: Look.snap } }
                    }
                    Rectangle {
                        anchors.bottom: parent.bottom
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: tab.on ? parent.width - 20 : 0
                        height: 3
                        radius: 1.5
                        color: Look.accent
                        Behavior on width { enabled: bar.started && !Look.still; NumberAnimation { duration: Look.enter; easing.type: Easing.BezierSpline; easing.bezierCurve: Look.ease } }
                    }
                    Rectangle {
                        anchors.fill: parent
                        anchors.topMargin: 10
                        anchors.bottomMargin: 10
                        radius: 12
                        color: "transparent"
                        border.color: Look.accent
                        border.width: 2.5
                        visible: tab.visualFocus
                    }
                }
                contentItem: Words {
                    id: label
                    text: tab.modelData[1]
                    style: "label"
                    color: tab.on ? Look.accent : tab.hovered ? Look.text : Look.text2
                    font.weight: tab.on ? Font.Bold : Font.DemiBold
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    wrapMode: Text.NoWrap
                    Accessible.ignored: true
                }
            }
        }
    }

    // The running build, from any other page
    Tap {
        id: buildPill
        readonly property bool compact: bar.width < tabs.x + tabs.width + 290
        visible: backend.state === "building" && bar.page !== "build"
        anchors.right: parent.right
        anchors.rightMargin: Look.gutter
        anchors.verticalCenter: parent.verticalCenter
        implicitHeight: 44
        implicitWidth: running.implicitWidth + (compact ? 20 : 28)
        radius: 22
        fill: Look.card
        edge: Look.cardStroke
        text: "Building " + (backend.game.name || "") + ", " + (backend.progress.percent || 0) + " %"
        onClicked: bar.pick("build")
        contentItem: Item {
            Row {
                id: running
                anchors.centerIn: parent
                spacing: buildPill.compact ? 8 : 10
                Nut { width: 30; height: 30; border.width: 2; open: backend.progress.overall || 0; knocks: !backend.progress.stopping; anchors.verticalCenter: parent.verticalCenter }
                Words { visible: !buildPill.compact; text: "Building"; style: "label"; font.pixelSize: 14; anchors.verticalCenter: parent.verticalCenter; Accessible.ignored: true }
                Strip { visible: !buildPill.compact; width: 90; fraction: backend.progress.overall || 0; anchors.verticalCenter: parent.verticalCenter }
                Words { text: (backend.progress.percent || 0) + " %"; style: "label"; font.pixelSize: 14; anchors.verticalCenter: parent.verticalCenter; Accessible.ignored: true }
            }
        }
    }

    Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: Look.cardStroke }
}
