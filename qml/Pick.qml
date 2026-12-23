import QtQuick
import QtQuick.Controls.Basic

ComboBox {
    id: c
    implicitHeight: 40
    font.pixelSize: 16
    textRole: "label"
    valueRole: "key"
    palette.text: "#14222d"
    palette.buttonText: "#14222d"
    palette.base: "#ffffff"
    palette.window: "#ffffff"
    background: Rectangle {
        radius: 6
        color: "#ffffff"
        border.width: c.visualFocus ? 3 : 2
        border.color: c.visualFocus ? "#f0a500" : "#9aa8b3"
    }
}
