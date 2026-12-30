// Developed by @davdxpx
import QtQuick

// Something that needs attention: what happened, what to do, and the button for it.
Rectangle {
    id: notice

    property string title: ""
    property string advice: ""
    property bool bad: true
    default property alias actions: end.data

    radius: Look.cardRadius
    color: bad ? Look.dangerTint : Look.warnTint
    implicitHeight: Math.max(words.implicitHeight, end.implicitHeight) + 28
    Accessible.role: Accessible.AlertMessage
    Accessible.name: title + ". " + advice

    Pic { id: pic; x: 18; name: "warning"; size: 24; ink: notice.bad ? Look.danger : Look.text; kernel: ink; anchors.verticalCenter: parent.verticalCenter }
    Column {
        id: words
        anchors.left: pic.right
        anchors.leftMargin: 14
        anchors.right: end.children.length > 0 ? end.left : parent.right
        anchors.rightMargin: end.children.length > 0 ? 14 : 18
        anchors.verticalCenter: parent.verticalCenter
        spacing: 1
        Words { width: parent.width; style: "label"; text: notice.title; Accessible.ignored: true }
        Words { width: parent.width; style: "small"; color: Look.text; text: notice.advice; visible: text !== ""; Accessible.ignored: true }
    }
    Row {
        id: end
        visible: children.length > 0
        anchors.right: parent.right
        anchors.rightMargin: 14
        anchors.verticalCenter: parent.verticalCenter
        spacing: 8
    }
}
