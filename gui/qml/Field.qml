// Developed by @davdxpx
import QtQuick
import QtQuick.Controls.Basic

// A line to type in, with its label above it.
Column {
    id: field

    property string label: ""
    property alias hint: input.placeholderText
    property alias text: input.text
    property alias inputMethodHints: input.inputMethodHints
    property alias maximumLength: input.maximumLength
    property alias validator: input.validator

    signal accepted()

    function selectAll() { input.selectAll() }
    function forceActiveFocus() { input.forceActiveFocus() }

    spacing: 6

    Words { text: field.label; style: "label"; font.pixelSize: 14; Accessible.ignored: true }
    TextField {
        id: input
        width: parent.width
        height: 46
        leftPadding: 14
        rightPadding: 14
        placeholderTextColor: Look.text2
        color: Look.text
        selectionColor: Look.banana
        selectedTextColor: Look.bananaInk
        font.family: Look.sans
        font.pixelSize: 15
        Accessible.name: field.label
        onAccepted: field.accepted()
        background: Rectangle {
            radius: Look.buttonRadius
            color: Look.tint
            border.color: input.activeFocus ? Look.accent : Look.cardStroke
            border.width: input.activeFocus ? 2.5 : 1
        }
    }
}
