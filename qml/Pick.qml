import QtQuick
import QtQuick.Controls.Basic

ComboBox {
    id: c
    implicitHeight: 40
    font.pixelSize: 16
    textRole: "label"
    valueRole: "key"
    palette.text: Theme.ink
    palette.buttonText: Theme.ink
    palette.base: Theme.bg
    palette.window: Theme.bg
    background: Rectangle {
        radius: 6
        color: Theme.bg
        border.width: c.visualFocus ? 3 : 2
        border.color: c.visualFocus ? "#f0a500" : Theme.edge
    }
}
