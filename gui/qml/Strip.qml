// Developed by @davdxpx
import QtQuick

// The app's one progress bar: 6 high, banana deep on its track. Without a count a soft light glides through, so it never reads as a percent.
Rectangle {
    id: strip

    property real fraction: 0
    property bool counted: true

    implicitHeight: 6
    radius: 3
    color: Look.cardStroke
    Accessible.role: Accessible.ProgressBar

    Rectangle {
        visible: strip.counted
        width: Math.max(strip.fraction > 0 ? 6 : 0, strip.width * Math.min(1, strip.fraction))
        height: parent.height
        radius: 3
        color: Look.dark ? Look.bananaDeep : Look.accent
        Behavior on width { enabled: !Look.still; NumberAnimation { duration: Look.progress; easing.type: Easing.OutCubic } }
    }
    Item {
        anchors.fill: parent
        visible: !strip.counted
        clip: true
        Rectangle { anchors.fill: parent; radius: 3; color: Look.dark ? Look.bananaDeep : Look.accent; opacity: 0.3 }
        Rectangle {
            id: light
            property real t: 0.5
            width: parent.width * 0.45
            height: parent.height
            x: -width + t * (parent.width + width)
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: Look.dark ? "#00F2B705" : "#009A6400" }
                GradientStop { position: 0.5; color: Look.dark ? Look.bananaDeep : Look.accent }
                GradientStop { position: 1; color: Look.dark ? "#00F2B705" : "#009A6400" }
            }
            NumberAnimation on t {
                running: !strip.counted && strip.visible && !Look.still
                from: 0; to: 1; duration: 1500; loops: Animation.Infinite
            }
        }
    }
}
