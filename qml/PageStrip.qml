import QtQuick
import QtQuick.Controls.Basic

ListView {
    id: strip
    required property var doc
    property int current: 0
    property var chosen: null
    property bool ticking: false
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
        readonly property real thumb: strip.ticking ? strip.width - 126 : strip.width - 48
        width: strip.width
        height: frame.height
        Rectangle {
        id: frame
        x: 16
        width: strip.width - 34
        height: picture.height + (strip.ticking ? 16 : 34)
        radius: 6
        color: Theme.bg
        border.width: 2
        border.color: cell.index === strip.current ? Theme.link : area.containsMouse ? Theme.edge : Theme.bg
        Image {
            id: picture
            x: strip.ticking ? 48 : 7
            y: strip.ticking ? 8 : 7
            width: cell.thumb
            height: Math.min(200, width * cell.size[1] / cell.size[0])
            fillMode: Image.PreserveAspectFit
            asynchronous: true
            opacity: !strip.chosen || strip.chosen.indexOf(cell.index) >= 0 ? 1 : 0.35
            source: "image://pdf/" + strip.doc.key + "/" + cell.index + "/"
            sourceSize.width: Math.round(width * Screen.devicePixelRatio)
        }
        Text { x: strip.ticking ? parent.width - 22 - width / 2 : (parent.width - width) / 2; y: strip.ticking ? (parent.height - height) / 2 : parent.height - height - 4; text: cell.index + 1; font.pixelSize: 15; color: Theme.ink }
        Rectangle {
            visible: strip.ticking
            readonly property bool ticked: !!strip.chosen && strip.chosen.indexOf(cell.index) >= 0
            x: 11
            y: (parent.height - height) / 2
            width: 26
            height: 26
            radius: 6
            color: ticked ? Theme.main : Theme.bg
            border { width: 2; color: ticked ? Theme.main : Theme.edge }
            Icon { anchors.centerIn: parent; visible: parent.ticked; name: "tick"; color: "white" }
        }
        MouseArea { id: area; cursorShape: Qt.PointingHandCursor; anchors.fill: parent; hoverEnabled: true; onClicked: strip.picked(cell.index) }
        }
        Accessible.role: strip.ticking ? Accessible.CheckBox : Accessible.Button
        Accessible.checked: !!strip.chosen && strip.chosen.indexOf(index) >= 0
        Accessible.name: "Página " + (index + 1)
    }
}
