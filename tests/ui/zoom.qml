import QtQuick

// Ctrl and the wheel zoom around the mouse and say the level.
Steps {
    id: t
    readonly property Item sheet: find(win.reader, "page0")
    readonly property point at: Qt.point(560, 380)
    property var under: []
    property int level: 0
    function here() { const p = sheet.mapFromItem(null, at.x, at.y); return [p.x / sheet.width, p.y / sheet.height] }
    function wheel(times, delta) {
        hand.mouseMove(root, at.x, at.y, 0, Qt.NoButton, Qt.NoModifier)
        under = here(); level = win.reader.percent()
        for (let i = 0; i < times; i++) hand.mouseWheel(root, at.x, at.y, Qt.NoButton, Qt.ControlModifier, 0, delta, 0)
    }
    function kept() {
        const now = here(), dx = (now[0] - under[0]) * sheet.width, dy = (now[1] - under[1]) * sheet.height
        return Math.abs(dx) < 2 && Math.abs(dy) < 2 || fail("the point moved " + dx.toFixed(1) + ", " + dy.toFixed(1))
    }
    // The level is in the toolbar and, large, over the page.
    function told() { return all(i => i.text === win.reader.percent() + "%" && i.lineCount === 1).length === 2 }
    todo: [
        ["larger than the window", () => wheel(8, 120), () => win.reader.percent() > level * 2 && sheet.width > win.width / 2 && told()],
        ["closer", () => wheel(3, 120), () => win.reader.percent() > level && told() && kept()],
        ["the level goes away", () => {}, () => all(i => i.text === win.reader.percent() + "%" && i.lineCount === 1).length === 1],
        ["farther", () => wheel(2, -120), () => win.reader.percent() < level && told() && kept()],
        ["no Ctrl, no zoom", () => { level = win.reader.percent(); hand.mouseWheel(root, at.x, at.y, Qt.NoButton, Qt.NoModifier, 0, -120, 0) }, n => n > 20 && win.reader.percent() === level]
    ]
}
