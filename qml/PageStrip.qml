import QtQuick
import QtQuick.Controls.Basic

ListView {
    id: strip
    required property var doc
    property int current: 0
    property var chosen: null
    signal picked(int index)
    clip: true
    model: doc ? doc.sizes.length : 0
    spacing: 10
    topMargin: 14
    bottomMargin: 14
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ScrollBar { }
    onCurrentChanged: positionViewAtIndex(current, ListView.Contain)
    delegate: Item {
        id: cell
        required property int index
        readonly property var size: strip.doc.sizes[index]
        readonly property real thumb: strip.width - 48
        width: strip.width
        height: frame.height
        Rectangle {
        id: frame
        x: 16
        width: strip.width - 34
        height: picture.height + 34
        radius: 6
        border.width: 2
        border.color: cell.index === strip.current ? "#0b5394" : area.containsMouse ? "#9aa8b3" : "#ffffff"
        Image {
            id: picture
            x: 7
            y: 7
            width: cell.thumb
            height: Math.min(200, width * cell.size[1] / cell.size[0])
            fillMode: Image.PreserveAspectFit
            asynchronous: true
            opacity: !strip.chosen || strip.chosen.indexOf(cell.index) >= 0 ? 1 : 0.35
            source: "image://pdf/" + strip.doc.key + "/" + cell.index + "/"
            sourceSize.width: Math.round(width * Screen.devicePixelRatio)
        }
        Text { anchors { bottom: parent.bottom; bottomMargin: 4; horizontalCenter: parent.horizontalCenter } text: cell.index + 1; font.pixelSize: 15; color: "#14222d" }
        MouseArea { id: area; anchors.fill: parent; hoverEnabled: true; onClicked: strip.picked(cell.index) }
        }
        Accessible.role: Accessible.Button
        Accessible.name: "Página " + (index + 1)
    }
}
