// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Window

// The value of a row as a small button that opens the list to pick from. choices: [{key, label}]
Push {
    id: choice

    property var choices: []
    property string picked: ""
    property string title: ""
    property string none: ""   // the words while nothing listed is picked; "" shows the first choice

    signal pick(string key)

    text: (choices.find(c => c.key === picked) || none !== "" && { "label": none } || choices[0] || { "label": "" }).label
    Accessible.name: title + ", " + text
    implicitHeight: 38
    implicitWidth: words.implicitWidth + 58
    onClicked: menu.opened ? menu.close() : menu.open()

    contentItem: Item {
        Words {
            id: words
            x: 16
            text: choice.text
            style: "label"
            font.pixelSize: 14
            wrapMode: Text.NoWrap
            anchors.verticalCenter: parent.verticalCenter
            Accessible.ignored: true
        }
        Pic {
            name: "chevron-down"
            size: 16
            ink: Look.text2
            anchors.right: parent.right
            anchors.rightMargin: 12
            anchors.verticalCenter: parent.verticalCenter
        }
    }

    TextMetrics {
        id: widest
        font.family: Look.sans
        font.pixelSize: 14
        font.weight: Font.Medium
        text: {
            let best = ""
            for (let i = 0; i < choice.choices.length; i++) {
                const label = choice.choices[i].label || ""
                if (label.length > best.length)
                    best = label
            }
            return best
        }
    }

    Menu {
        id: menu
        x: {
            const want = choice.width - width
            const pos = choice.mapToItem(null, 0, 0)
            const winW = choice.Window.window ? choice.Window.window.width : 900
            const minX = 12 - pos.x
            const maxX = winW - 12 - pos.x - width
            return Math.max(minX, Math.min(maxX, want))
        }
        y: choice.height + 6
        padding: 6
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent
        width: Math.min(Math.max(choice.width, 190, Math.ceil(widest.advanceWidth) + 52), (choice.Window.window ? choice.Window.window.width : 900) - 24)
        enter: Transition { NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Look.enter } }
        exit: Transition { NumberAnimation { property: "opacity"; from: 1; to: 0; duration: Look.snap } }
        background: Rectangle {
            radius: 16
            color: Look.card
            border.color: Look.cardStroke
            border.width: 1
        }
        Instantiator {
            model: choice.choices
            delegate: MenuItem {
                id: item
                required property var modelData
                text: modelData.label
                implicitHeight: 42
                onTriggered: choice.pick(modelData.key)
                contentItem: Words {
                    leftPadding: 8
                    text: item.text
                    style: "label"
                    font.pixelSize: 14
                    color: choice.picked === item.modelData.key ? Look.bananaInk : Look.text
                    wrapMode: Text.NoWrap
                    elide: Text.ElideRight
                    verticalAlignment: Text.AlignVCenter
                    Accessible.ignored: true
                }
                background: Rectangle {
                    radius: 11
                    color: choice.picked === item.modelData.key ? Look.banana : item.highlighted ? Look.tint : "transparent"
                }
            }
            onObjectAdded: (index, object) => menu.insertItem(index, object)
            onObjectRemoved: (index, object) => menu.removeItem(object)
        }
    }
}
