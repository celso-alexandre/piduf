import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

RowLayout {
    id: reader
    required property var doc
    property string mode: "whole"
    property real zoom: 1
    property var hits: []
    property int hit: -1
    readonly property int current: list.shown
    readonly property int count: doc.sizes.length
    readonly property real screenScale: 96 / 72
    spacing: 0

    function pageScale(i) {
        const [w, h] = doc.sizes[i]
        if (mode === "whole") return Math.min((list.width - 60) / w, (list.height - 40) / h)
        if (mode === "width") return (list.width - 60) / w
        return zoom * screenScale
    }
    function percent() { return Math.round(pageScale(current) / screenScale * 100) }
    // The point of the page under (x, y) stays under it.
    function setZoom(factor, x, y) {
        if (x === undefined) { x = list.width / 2; y = list.height / 2 }
        const at = list.indexAt(list.contentWidth / 2, list.contentY + y)
        const i = at >= 0 ? at : current
        const item = list.itemAtIndex(i)
        const old = pageScale(i), [w, h] = doc.sizes[i]
        const down = item ? (list.contentY + y - item.y) / (h * old) : 0
        const across = (list.contentX + x - (list.contentWidth - w * old) / 2) / (w * old)
        zoom = Math.max(0.1, Math.min(6, old / screenScale * factor))
        mode = "free"
        const now = pageScale(i)
        list.forceLayout()
        list.positionViewAtIndex(i, ListView.Beginning)
        const moved = list.itemAtIndex(i)
        if (moved) list.contentY = moved.y + down * h * now - y
        list.contentX = Math.max(0, Math.min(list.contentWidth - list.width, (list.contentWidth - w * now) / 2 + across * w * now - x))
        list.returnToBounds()
        flash()
    }
    function setMode(m) { const keep = current; mode = m; Qt.callLater(() => go(keep)); flash() }
    function flash() { badge.opacity = 1; fade.stop(); linger.restart() }
    function go(i) { list.positionViewAtIndex(Math.max(0, Math.min(count - 1, i)), ListView.Beginning); list.contentY -= 20 }
    function setHits(found) { hits = found; hit = found.length ? 0 : -1; showHit() }
    function nextHit(step) { if (hits.length) { hit = (hit + step + hits.length) % hits.length; showHit() } }
    function showHit() {
        if (hit < 0) return
        go(hits[hit].page)
        const y = hits[hit].box[1] * doc.sizes[hits[hit].page][1] * pageScale(hits[hit].page)
        if (y > list.height * 0.7) list.contentY += y - list.height / 3
    }

    Rectangle {
        Layout.preferredWidth: 176
        Layout.fillHeight: true
        color: Theme.strip
        PageStrip {
            anchors.fill: parent
            doc: reader.doc
            current: reader.current
            onPicked: i => reader.go(i)
        }
        Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: Theme.line }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.fillHeight: true
        color: Theme.desk
        HoverHandler { id: mouse }
        ListView {
            id: list
            property int shown: 0
            // Between two pages the last one still counts.
            function see() { const i = indexAt(contentWidth / 2, contentY + height / 2); if (i >= 0) shown = i }
            onContentYChanged: { see(); Qt.callLater(see) }
            onHeightChanged: Qt.callLater(see)
            onContentHeightChanged: Qt.callLater(see)
            anchors.fill: parent
            clip: true
            spacing: 20
            topMargin: 20
            bottomMargin: 20
            model: reader.count
            cacheBuffer: 1200
            contentWidth: { let w = width; for (let i = 0; i < Math.min(reader.count, 200); i++) w = Math.max(w, reader.doc.sizes[i][0] * reader.pageScale(i) + 60); return w }
            flickableDirection: Flickable.AutoFlickIfNeeded
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar { }
            ScrollBar.horizontal: ScrollBar { policy: list.contentWidth > list.width + 1 ? ScrollBar.AsNeeded : ScrollBar.AlwaysOff }
            WheelHandler {
                acceptedModifiers: Qt.ControlModifier
                onWheel: e => reader.setZoom(Math.pow(1.0015, e.angleDelta.y), mouse.point.position.x, mouse.point.position.y)
            }
            delegate: Item {
                id: row
                required property int index
                readonly property real k: reader.pageScale(index)
                width: list.contentWidth
                height: paper.height
                Rectangle {
                    id: paper
                    objectName: "page" + row.index
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: reader.doc.sizes[row.index][0] * row.k
                    height: reader.doc.sizes[row.index][1] * row.k
                    color: "white"
                    // Redrawn sharp once the zoom settles; until then the old picture stretches.
                    property int sharp: 0
                    readonly property int wanted: Math.min(5000, Math.round(width * Screen.devicePixelRatio))
                    onWantedChanged: if (sharp === 0) sharp = wanted; else settle.restart()
                    Component.onCompleted: sharp = wanted
                    Timer { id: settle; interval: 150; onTriggered: paper.sharp = paper.wanted }
                    Image {
                        anchors.fill: parent
                        asynchronous: true
                        cache: false
                        retainWhileLoading: true
                        source: "image://pdf/" + reader.doc.key + "/" + row.index + "/"
                        sourceSize.width: paper.sharp
                    }
                    Repeater {
                        model: reader.hits.map((h, i) => ({ page: h.page, box: h.box, n: i })).filter(h => h.page === row.index)
                        Rectangle {
                            required property var modelData
                            x: modelData.box[0] * paper.width - 1
                            y: modelData.box[1] * paper.height - 1
                            width: modelData.box[2] * paper.width + 2
                            height: modelData.box[3] * paper.height + 2
                            color: modelData.n === reader.hit ? "#88f07800" : "#66ffd400"
                        }
                    }
                }
            }
        }
        Rectangle {
            id: badge
            anchors { top: parent.top; topMargin: 28; horizontalCenter: parent.horizontalCenter }
            width: Math.max(120, level.implicitWidth + 48)
            height: level.implicitHeight + 20
            radius: 6
            color: "#d914222e"
            opacity: 0
            visible: opacity > 0
            Text { id: level; anchors.centerIn: parent; text: reader.percent() + "%"; font { pixelSize: 30; bold: true } color: "white"; Accessible.role: Accessible.AlertMessage; Accessible.name: "Zoom " + text }
            Timer { id: linger; interval: 900; onTriggered: fade.start() }
            NumberAnimation { id: fade; target: badge; property: "opacity"; to: 0; duration: 300 }
        }
    }
}
