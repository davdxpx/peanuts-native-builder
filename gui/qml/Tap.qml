// Developed by @davdxpx
import QtQuick
import QtQuick.Templates as T

// What a press needs everywhere: mouse, keyboard, a screen reader's name, the focus ring, and the app's small dip.
T.AbstractButton {
    id: tap

    property real radius: Look.buttonRadius
    property color fill: "transparent"
    property color edge: "transparent"
    property bool dips: true
    property bool live: true   // false: it only shows something, what is on it still works

    hoverEnabled: live
    focusPolicy: live ? Qt.StrongFocus : Qt.NoFocus
    Accessible.role: live ? Accessible.Button : Accessible.StaticText
    Accessible.name: text
    Accessible.onPressAction: click()
    Keys.onReturnPressed: click()
    Keys.onEnterPressed: click()

    HoverHandler { cursorShape: tap.enabled && tap.live ? Qt.PointingHandCursor : Qt.ArrowCursor }

    scale: down && live && dips && !Look.still ? Math.max(0.97, 1 - 6 / Math.max(1, width)) : 1
    Behavior on scale { NumberAnimation { duration: Look.snap; easing.type: Easing.BezierSpline; easing.bezierCurve: Look.ease } }

    background: Rectangle {
        radius: tap.radius
        color: tap.fill
        border.color: tap.edge
        border.width: tap.edge.a > 0 ? 1.5 : 0

        Rectangle {
            anchors.fill: parent
            radius: parent.radius
            color: tap.down ? Look.press : Look.hover
            opacity: tap.enabled && tap.live && (tap.hovered || tap.down) ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: Look.snap } }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -4
            radius: parent.radius + 4
            color: "transparent"
            border.color: Look.accent
            border.width: 2.5
            visible: tap.visualFocus
        }
    }
}
