import QtQuick
import QtQuick.Controls.Basic

Button {
    id: b
    property string kind: "plain"
    property bool on: false
    property string symbol: ""
    property int count: 0
    property bool compact: false
    readonly property color ink: !enabled ? Theme.soft : kind === "main" ? "#ffffff" : kind === "danger" ? Theme.bad : kind === "link" ? Theme.link : Theme.ink
    implicitHeight: 44
    implicitWidth: Math.max(44, implicitContentWidth + leftPadding + rightPadding)
    leftPadding: 14
    rightPadding: 14
    font.pixelSize: 16
    font.bold: kind === "main" || on
    focusPolicy: Qt.TabFocus
    ToolTip.visible: compact && hovered
    ToolTip.delay: 300
    ToolTip.text: text
    contentItem: Item {
        implicitWidth: (icon.visible ? icon.width : 0) + (label.visible ? label.implicitWidth : 0) + (icon.visible && label.visible ? 8 : 0) + (badge.visible ? badge.width + 8 : 0)
        implicitHeight: label.implicitHeight
        Row {
            anchors.centerIn: parent
            spacing: 8
            Icon { id: icon; visible: b.symbol !== ""; name: b.symbol; color: b.ink; anchors.verticalCenter: parent.verticalCenter }
            Text { id: label; visible: text !== ""; text: b.compact ? "" : b.text; font: b.font; elide: Text.ElideRight; color: b.ink; anchors.verticalCenter: parent.verticalCenter; width: icon.visible || badge.visible ? implicitWidth : Math.min(implicitWidth, b.availableWidth) }
            Rectangle {
                id: badge
                visible: b.count > 0
                width: Math.max(24, number.implicitWidth + 14)
                height: 24
                radius: 12
                color: Theme.main
                anchors.verticalCenter: parent.verticalCenter
                Text { id: number; anchors.centerIn: parent; text: b.count; font { pixelSize: 15; bold: true } color: "#ffffff" }
            }
        }
    }
    background: Rectangle {
        radius: 6
        color: b.kind === "main" ? (!b.enabled ? Theme.bar : b.down || b.hovered ? Theme.mainDown : Theme.main)
            : b.on ? Theme.on : b.down || (b.hovered && b.enabled) ? Theme.hover : b.kind === "line" || b.kind === "danger" ? Theme.bg : "transparent"
        border.width: b.visualFocus ? 3 : b.kind === "line" || b.kind === "danger" ? 2 : 0
        border.color: b.visualFocus ? "#f0a500" : b.on ? Theme.link : b.kind === "danger" ? Theme.bad : Theme.edge
    }
}
