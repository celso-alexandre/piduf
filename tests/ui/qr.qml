import QtQuick

// Small dense pictures reach the window: right colours, and solid. A clear pixel there
// looks right in a plain grab, but the desktop lets what is behind the window through.
Steps {
    id: t
    readonly property int big: 41
    readonly property int fine: 86
    property size room: Qt.size(2551, 1372)
    function points() {
        const out = [place(297.5, 421), place(40.7, 421), place(554.3, 421)]
        for (let y = 0; y < big; y++) for (let x = 0; x < big; x++) out.push(place(400 + (x + 0.5) * 3, 70 + (y + 0.5) * 3))
        for (let y = 0; y < fine; y++) for (let x = 0; x < fine; x++) out.push(place(80 + (x + 0.5) / 2, 70 + (y + 0.5) / 2))
        return out
    }
    // Same rule as in make.py.
    function dark(x, y) { return (3 * x * x + 5 * y + x * y) % 7 < 3 }
    function solid(list) { return list.filter(c => c.length === 8 && c.slice(0, 2) === "ff").length === list.length }
    function check(n) {
        // A desktop may undo a resize asked for too early.
        if (win.width !== room.width || win.height !== room.height) { win.width = room.width; win.height = room.height; return false }
        if (n < 30 || !sheetSeen || (win.printing && (!view.sheet || view.sheet.version !== view.version))) return false
        const squares = colors.slice(3, 3 + big * big), dots = colors.slice(3 + big * big)
        if (!solid(squares)) return fail("the big picture is see-through")
        if (!solid(dots)) return fail("the dense picture is see-through")
        const wrong = squares.filter((c, i) => { const v = parseInt(c.slice(-2), 16); return dark(i % big, Math.floor(i / big)) ? v > 40 : v < 215 }).length
        if (wrong) return n > 100 && fail(wrong + " squares have the wrong colour")
        // Too dense to compare dot by dot: every part must have its share of ink (3 of 7).
        const part = fine / 2, ink = [0, 0, 0, 0]
        dots.forEach((c, i) => ink[(i % fine < part ? 0 : 1) + (i < fine * part ? 0 : 2)] += 1 - parseInt(c.slice(-2), 16) / 255)
        const share = ink.map(v => v / part / part)
        if (share.some(v => v < 0.3 || v > 0.56)) return n > 100 && fail("ink in the dense picture: " + share.map(v => v.toFixed(2)))
        return true
    }
    todo: [
        ["reader", () => {}, check],
        ["wide window", () => { enter(); view.setPrinters(printers()) }, check],
        ["black and white", () => view.grey = true, check],
        ["one page", () => view.typed = "2", check],
        ["other queue", () => view.chooseQueue(1), check],
        ["taller window", () => room = Qt.size(2100, 1700), check]
    ]
}
