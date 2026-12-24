// Developed by @davdxpx
pragma Singleton
import QtQuick

// The look of Peanuts Native (Classic): the app's bn_* colours by day and by night, its type, corners and motion (Ui.java, Motion.java).
QtObject {
    readonly property bool dark: backend.dark
    readonly property bool still: backend.reduced

    readonly property color bg: dark ? "#17120C" : "#FFF6E0"
    readonly property color card: dark ? "#241C14" : "#FFFDF6"
    readonly property color cardStroke: dark ? "#3A2E20" : "#F1DFAE"
    readonly property color tint: dark ? "#3A2D17" : "#FFF0C2"
    readonly property color banana: "#FFD43B"
    readonly property color bananaDeep: "#F2B705"
    readonly property color bananaInk: "#3B2611"
    readonly property color text: dark ? "#FFF1D2" : "#3B2A1A"
    readonly property color text2: dark ? "#CDB48C" : "#7A6347"
    readonly property color accent: dark ? "#FFD43B" : "#9A6400"
    readonly property color leaf: dark ? "#7FC79A" : "#1E5B3A"
    readonly property color leafInk: dark ? "#10241A" : "#FFF6E0"
    readonly property color danger: dark ? "#FF9670" : "#B83A12"
    readonly property color dangerTint: dark ? "#3D2016" : "#FDE3D8"
    readonly property color warnTint: dark ? "#3F3014" : "#FFE7B0"
    readonly property color hover: Qt.rgba(text.r, text.g, text.b, 0.06)
    readonly property color press: Qt.rgba(text.r, text.g, text.b, 0.12)

    readonly property string display: "Segoe UI Variable Display"
    readonly property string sans: "Segoe UI Variable Text"
    readonly property string mono: "Cascadia Mono"

    readonly property int cardRadius: 20
    readonly property int buttonRadius: 14
    readonly property int gutter: 28

    // Motion: a duration for each kind of event, one easing. Reduced motion keeps the fades and drops everything that moves.
    readonly property int snap: 90
    readonly property int enter: 180
    readonly property int emphasis: 320
    readonly property int progress: 300
    readonly property var ease: [0.2, 0, 0, 1, 1, 1]

    // how far a kit was tried: good, warn, bad, "" for quiet
    function tone(t) { return t === "good" ? leaf : t === "warn" ? accent : t === "bad" ? danger : text2 }

    function hex(c) { return c.toString().slice(-6) }
}
