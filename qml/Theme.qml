pragma Singleton
import QtQuick

// Everything around the page. The page itself is always white, as it prints.
QtObject {
    property string mode: "system"
    // Told by the launcher, because the sandbox has no way to ask. Undefined without one.
    property var systemDark
    readonly property bool dark: mode === "dark" || (mode === "system" && (systemDark ?? Qt.styleHints.colorScheme === Qt.Dark))
    readonly property color bg: dark ? "#1f262c" : "#ffffff"
    readonly property color ink: dark ? "#eaf0f4" : "#14222d"
    readonly property color soft: dark ? "#b3c0ca" : "#41525f"
    readonly property color desk: dark ? "#12171b" : "#c9d2d9"
    readonly property color strip: dark ? "#1a2025" : "#eef1f4"
    readonly property color bar: dark ? "#161b20" : "#dde3e8"
    readonly property color hover: dark ? "#2a333a" : "#eaeff3"
    readonly property color line: dark ? "#3a454e" : "#b4c0c9"
    readonly property color edge: dark ? "#667581" : "#9aa8b3"
    readonly property color on: dark ? "#17374f" : "#e3eff9"
    readonly property color main: dark ? "#1f6fb5" : "#0b5394"
    readonly property color mainDown: dark ? "#195c97" : "#083d6e"
    readonly property color link: dark ? "#7db9ec" : "#0b5394"
    readonly property color bad: dark ? "#ffab85" : "#8f3200"
    readonly property color good: dark ? "#7fd0a0" : "#17663a"
    readonly property color warn: dark ? "#4a3512" : "#fff0d4"
}
