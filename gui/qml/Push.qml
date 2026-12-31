// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic

// A button: primary (banana yellow), tonal, soft (an outline), danger or quiet (words only). Big is a card's main action.
Tap {
    id: button

    property string kind: "tonal"
    property string pic: ""
    property bool big: false
    property string tip: ""   // a word on hover, such as the button's key

    readonly property color ink: kind === "primary" ? Look.bananaInk : kind === "danger" ? Look.danger : kind === "quiet" ? Look.accent : Look.text

    radius: big ? 16 : Look.buttonRadius
    fill: kind === "primary" ? Look.banana : kind === "tonal" ? Look.tint : kind === "danger" ? Look.dangerTint : "transparent"
    edge: kind === "soft" ? Look.cardStroke : "transparent"
    opacity: enabled ? 1 : 0.42
    implicitHeight: big ? 54 : 44
    implicitWidth: Math.max(64, row.implicitWidth + (kind === "quiet" ? 24 : big ? 44 : 36))

    Tip {
        visible: button.tip !== "" && button.hovered
        text: button.tip
    }

    contentItem: Item {
        Row {
            id: row
            anchors.centerIn: parent
            spacing: button.big ? 10 : 8

            Pic {
                visible: button.pic !== ""
                name: button.pic
                size: button.big ? 22 : 20
                ink: button.ink
                kernel: button.kind === "tonal" || button.kind === "soft" ? Look.accent : button.ink
                anchors.verticalCenter: parent.verticalCenter
            }
            Words {
                visible: button.text !== ""
                text: button.text
                style: "label"
                font.pixelSize: button.big ? 17 : 15
                font.weight: button.kind === "primary" || button.big ? Font.Bold : Font.DemiBold
                color: button.ink
                wrapMode: Text.NoWrap
                anchors.verticalCenter: parent.verticalCenter
                Accessible.ignored: true
            }
        }
    }
}
