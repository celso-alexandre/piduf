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
    function setZoom(factor) {
        const keep = current
        zoom = Math.max(0.1, Math.min(6, pageScale(keep) / screenScale * factor))
        mode = "free"
        Qt.callLater(() => go(keep))
    }
    function setMode(m) { const keep = current; mode = m; Qt.callLater(() => go(keep)) }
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
        color: "#eef1f4"
        PageStrip {
            anchors.fill: parent
            doc: reader.doc
            current: reader.current
            onPicked: i => reader.go(i)
        }
        Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: "#b4c0c9" }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.fillHeight: true
        color: "#c9d2d9"
        ListView {
            id: list
            property int shown: { const i = indexAt(contentWidth / 2, contentY + height / 2); return i >= 0 ? i : shownBefore() }
            property int last: 0
            function shownBefore() { return Math.min(last, count - 1) }
            onShownChanged: last = shown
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
                onWheel: e => reader.setZoom(e.angleDelta.y > 0 ? 1.15 : 1 / 1.15)
            }
            delegate: Item {
                id: row
                required property int index
                readonly property real k: reader.pageScale(index)
                width: list.contentWidth
                height: paper.height
                Rectangle {
                    id: paper
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: reader.doc.sizes[row.index][0] * row.k
                    height: reader.doc.sizes[row.index][1] * row.k
                    color: "#ffffff"
                    Image {
                        anchors.fill: parent
                        asynchronous: true
                        cache: false
                        retainWhileLoading: true
                        source: "image://pdf/" + reader.doc.key + "/" + row.index + "/"
                        sourceSize.width: Math.min(5000, Math.round(paper.width * Screen.devicePixelRatio))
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
    }
}
