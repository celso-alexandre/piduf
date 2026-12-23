import QtQuick
import QtQuick.Controls.Basic

Button {
    id: b
    property string kind: "plain"
    property bool on: false
    implicitHeight: 44
    implicitWidth: Math.max(44, implicitContentWidth + leftPadding + rightPadding)
    leftPadding: 14
    rightPadding: 14
    font.pixelSize: 16
    font.bold: kind === "main" || on
    focusPolicy: Qt.TabFocus
    contentItem: Text {
        text: b.text
        font: b.font
        elide: Text.ElideRight
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        color: !b.enabled ? "#5b6a76" : b.kind === "main" ? "#ffffff" : b.kind === "danger" ? "#8f3200" : b.kind === "link" ? "#0b5394" : "#14222d"
    }
    background: Rectangle {
        radius: 6
        color: b.kind === "main" ? (!b.enabled ? "#dde3e8" : b.down ? "#083d6e" : b.hovered ? "#0a4a85" : "#0b5394")
            : b.on ? "#e3eff9" : b.down ? "#d5dde3" : b.hovered && b.enabled ? "#eaeff3" : b.kind === "line" || b.kind === "danger" ? "#ffffff" : "transparent"
        border.width: b.visualFocus ? 3 : b.kind === "line" || b.kind === "danger" ? 2 : 0
        border.color: b.visualFocus ? "#f0a500" : b.on ? "#0b5394" : b.kind === "danger" ? "#a33a00" : "#9aa8b3"
    }
}
