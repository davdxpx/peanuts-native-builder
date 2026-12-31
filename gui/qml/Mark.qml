// Developed by @davdxpx
import QtQuick
import PeanutsBuilder 1.0

// A state as a round mark: done (the leaf check), now (a turning ring), next (an empty ring), warn, bad.
Rectangle {
    id: mark

    property string state_: "done"
    property int size: 26

    width: size
    height: size
    radius: size / 2
    color: state_ === "done" ? Look.leaf : state_ === "warn" ? Look.warnTint : state_ === "bad" ? Look.dangerTint : "transparent"
    border.width: state_ === "next" ? 2.5 : 0
    border.color: Look.cardStroke

    Pic {
        visible: mark.state_ === "done" || mark.state_ === "warn" || mark.state_ === "bad"
        anchors.centerIn: parent
        size: mark.size * 0.62
        name: mark.state_ === "done" ? "check" : "warning"
        ink: mark.state_ === "done" ? Look.leafInk : mark.state_ === "warn" ? Look.text : Look.danger
        kernel: ink
    }
    Ring {
        id: ring
        visible: mark.state_ === "now"
        anchors.fill: parent
        thickness: 2.75
        span: 100
        colour: Look.dark ? Look.bananaDeep : Look.accent
        track: Look.cardStroke
        RotationAnimator on rotation {
            running: ring.visible && !Look.still
            from: 0; to: 360; duration: 900; loops: Animation.Infinite
        }
    }
}
