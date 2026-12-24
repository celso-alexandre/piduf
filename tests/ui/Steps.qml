import QtQuick
import QtTest

// Runs "todo" on the print screen, one step at a time. A step is [name, action, check]:
// the check is asked at every frame until it returns true; a fourth item is how many frames it may take. "always" is asked at every frame too.
// Clicks and wheel turns are real events of the window.
QtObject {
    id: steps
    required property var win
    readonly property var view: win.preview
    readonly property Item desk: find(view, "desk")
    property Item page: null
    property var todo: []
    property int now: -1
    property int frames: 0
    property bool over: false
    property bool busy: false
    property var colors: []
    readonly property bool sheetSeen: colors[0] === "ffffffff" && colors[1] === "ff000000" && colors[2] === "ff000000"

    function find(item, name) {
        if (item.objectName === name) return item
        for (const child of item.children) { const found = find(child, name); if (found) return found }
        return null
    }
    readonly property TestEvent hand: TestEvent { }
    readonly property Item root: { let i = win.contentItem; while (i.parent) i = i.parent; return i }
    // Everything on screen, popups included, that passes the test.
    function all(test, item) {
        const out = []
        const look = i => { if (!i.visible) return; if (test(i)) out.push(i); for (const child of i.children) look(child) }
        look(item || root)
        return out
    }
    function button(name, item) { return all(i => i.kind !== undefined && (i.text === name || i.Accessible.name === name), item)[0] || null }
    function says(text, item) { return all(i => i.text !== undefined && i.kind === undefined && i.lineCount !== undefined && String(i.text).indexOf(text) >= 0, item).length > 0 }
    function click(item) {
        if (!item) { fail("nothing to click"); return }
        hand.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, 0)
    }
    // Where an item is in the window.
    function place4(item) { const a = item.mapToItem(null, 0, 0), b = item.mapToItem(null, item.width, item.height); return [a.x, a.y, b.x, b.y] }
    function settled() { return !!view.sheet && view.sheet.version === view.version && !!view.front && view.front.look.key === view.sheet.key }
    // A point of the A4 page made by make.py, in points from its top left corner.
    function place(x, y) {
        if (!win.printing) { if (!page) page = find(win.reader, "page0"); return page.mapToItem(null, x * page.width / 595, y * page.width / 595) }
        const k = desk.height / 841.89
        return desk.mapToItem(null, desk.width / 2 + (x - 297.5) * k, desk.height / 2 + (y - 421) * k)
    }
    // The middle and both sides of the black frame, right for every paper and size used here.
    function points() { return [place(297.5, 421), place(40.7, 421), place(554.3, 421)] }
    function always() { return "" }
    function paper(key, width, height) { return { key: key, width: width, height: height, left: 8.5, right: 8.5, top: 8.5, bottom: 8.5 } }
    function printers() {
        const make = (n, first) => ({ name: "piduf-teste-" + n, info: n, model: "Teste", device: "x", "default": first, ppd: decodeURIComponent(Qt.resolvedUrl("test.ppd").toString().replace("file://", "")), paper: "A4", papers: [paper("A4", 595.28, 841.89), paper("Letter", 612, 792)], options: { ColorModel: { "default": "RGB", choices: [["Gray", ""], ["RGB", ""]] } } })
        return [make("a", true), make("b", false)]
    }
    function enter() { win.printing = true; view.start(win.doc, 0) }
    function shows(page) { return sheetSeen && !!view.sheet && view.sheet.pages[view.at].page === page }
    function fail(why) { over = true; console.error("FAILED:", todo[Math.max(0, now)][0] + ":", why); Qt.exit(1) }
    function next() {
        if (over) return
        now++
        frames = 0
        if (now < todo.length) { todo[now][1](); return }
        over = true
        console.error("passed")
        Qt.exit(0)
    }
    function frame(seen) {
        // A click runs the event loop, and another frame may come from inside it.
        if (over || busy) return
        busy = true
        step(seen)
        busy = false
    }
    function step(seen) {
        colors = seen
        if (now < 0) { if (!win.doc) return; win.still = true; next(); return }
        const wrong = always()
        if (wrong) return fail(wrong)
        frames++
        if (todo[now][2](frames)) next()
        else if (frames > (todo[now][3] || 400)) fail("never happened; the window shows " + colors.slice(0, 3).join(" ") + (view.sending ? "; print stage " + view.stage + " " + view.problem : ""))
    }
}
