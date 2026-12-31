// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic

// A themed tooltip matching the active Light or Dark palette.
ToolTip {
    id: tip

    delay: 600
    padding: 8
    leftPadding: 12
    rightPadding: 12

    background: Rectangle {
        radius: 10
        color: Look.card
        border.color: Look.cardStroke
        border.width: 1
    }

    contentItem: Words {
        text: tip.text
        style: "small"
        color: Look.text
        wrapMode: Text.NoWrap
    }
}
