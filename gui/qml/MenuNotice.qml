// Developed by @davdxpx
import QtQuick

// The Linux AppImage asks once whether it goes into the app menu (docs/plan/linux.md); Settings › App changes the answer later.
Card {
    id: notice

    visible: backend.appMenu === "ask"
    pad: 16
    Accessible.role: Accessible.AlertMessage
    Accessible.name: heading.text + ". " + detail.text

    Item {
        width: parent.width
        implicitHeight: Math.max(tile.height, words.implicitHeight, end.implicitHeight)

        Rectangle {
            id: tile
            width: 42
            height: 42
            radius: 12
            color: Look.tint
            anchors.verticalCenter: parent.verticalCenter
            Pic { anchors.centerIn: parent; name: "add"; size: 22; kernel: Look.accent }
        }
        Column {
            id: words
            anchors.left: tile.right
            anchors.leftMargin: 14
            anchors.right: end.left
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            spacing: 4
            Words {
                id: heading
                width: parent.width
                style: "label"
                Accessible.ignored: true
                text: "Add Peanuts Native Builder to the app menu?"
            }
            Words {
                id: detail
                width: parent.width
                style: "small"
                color: Look.text2
                Accessible.ignored: true
                text: "It then starts from the menu, and the dock shows its peanut. Settings › App changes it later."
            }
        }
        Row {
            id: end
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Push { kind: "primary"; pic: "add"; text: "Add"; onClicked: backend.chooseAppMenu(true) }
            Push { kind: "quiet"; text: "Not now"; onClicked: backend.chooseAppMenu(false) }
        }
    }
}
