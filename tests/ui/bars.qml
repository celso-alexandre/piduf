import QtQuick

// The buttons on top fit from the narrowest window up, with and without the list of prints,
// the sheet and the settings to print keep their room, the list always shows how to close it and covers
// neither the settings nor "Imprimir", and the button of that list says its name and how many prints are going.
Steps {
    id: t
    property int width: win.minimumWidth
    function jobs(n) {
        const active = []
        for (let i = 0; i < n; i++) active.push({ id: i + 1, title: "convite " + (i + 1), state: i ? "pending" : "processing", printer: "Teste", mine: true, copies: "1", sheets: 1, sheet: false })
        return JSON.stringify({ active: active, done: [{ id: 90, title: "etiquetas", state: "completed" }] })
    }
    function bar() { return find(win.contentItem, win.printing ? "printBar" : "readBar") }
    function check() {
        const all4 = bar().children.filter(c => c.visible && c.width > 0).sort((a, b) => a.x - b.x)
        let edge = 0
        for (const c of all4) {
            const p = place4(c), name = c.text || c.placeholderText || c.symbol || c
            if (p[0] < edge - 0.5) return name + " covers its neighbour"
            if (p[2] > win.width - 10) return name + " is " + (win.width - p[2]) + " from the edge"
            if (c.kind !== undefined && c.width < c.implicitWidth - 0.5) return name + " is cut"
            edge = p[2]
        }
        const row = all4.find(c => c.kind === undefined && c.children.length > 3)
        if (row && row.width < row.implicitWidth - 0.5) return "the page buttons are cut"
        if (win.printing) {
            const p = place4(find(view, "turnButton")), d = place4(desk), all = place4(view), print = find(view, "printButton")
            if (view.front.width < 200 || p[0] < d[0] || p[2] > d[2] || d[2] > all[2]) return "no room for the sheet"
            const button4 = place4(print), box = place4(find(view, "scroller"))
            if (!print.visible || button4[2] > Math.min(all[2], win.width) - 10 || button4[3] > win.height || print.width < 200 || box[2] - box[0] < 300) return "no room for the settings"
            if (win.queueOpen) {
                const list = place4(find(win.contentItem, "prints"))
                if (list[2] > box[0] && list[0] < box[2]) return "the list covers the settings"
                if (win.width >= 1380 && list[0] < button4[2]) return "the list covers the sheet for no reason"
            }
        }
        if (win.queueOpen) {
            const close = find(win.contentItem, "closePrints"), list = place4(find(win.contentItem, "prints")), c = place4(close)
            if (!close.visible || c[0] < list[0] || c[2] > list[2] || c[1] < list[1] || c[2] > win.width || list[2] - list[0] < 370) return "no way to close the list"
        }
        return all4.length < 4 ? "buttons are missing" : ""
    }
    function sweep(name, action) {
        return ["" + name, () => { action(); width = win.minimumWidth; win.width = width }, n => {
            if (n % 3 || win.width !== width) return false
            const wrong = check()
            if (wrong) return fail(wrong + ", window " + width + " wide")
            width += 30
            if (width > 1700) return true
            win.width = width
            return false
        }, 2000]
    }
    function named(count) {
        const b = button(count ? "Imprimindo" : "Impressões", bar())
        return !!b && b.count === count && (count === 0 || says(String(count), b)) && !button(count ? "Impressões" : "Imprimindo", bar())
    }
    function both(where, count) {
        return [
            [where + ": " + count + " prints", () => { win.queueOpen = false; view.backend.queueJson = jobs(count) }, () => named(count)],
            sweep(where + ", " + count + " prints", () => {}),
            [where + ": open the list", () => { click(button(count ? "Imprimindo" : "Impressões", bar())); view.backend.queueJson = jobs(count) }, n => { view.backend.queueJson = jobs(count); return win.queueOpen && says("etiquetas") && (count ? says("convite " + count) : says("Nada imprimindo agora.")) }],
            sweep(where + ", " + count + " prints, list open", () => view.backend.queueJson = jobs(count)),
            [where + ": close the list at the first size of the window", () => { win.width = 1280; click(find(win.contentItem, "closePrints")) }, n => n > 5 && (!win.queueOpen && !says("etiquetas") || fail("the list stays"))],
            [where + ": open it and press Escape", () => { win.queueOpen = true; hand.keyClick(Qt.Key_Escape, Qt.NoModifier, 0) }, n => n > 5 && (!win.queueOpen && win.printing === (where === "print") || fail("Escape did something else"))]
        ]
    }
    todo: both("reader", 0).concat(both("reader", 12))
        .concat([["print screen", () => { enter(); view.setPrinters(printers()) }, () => settled()]])
        .concat(both("print", 0)).concat(both("print", 12))
}
