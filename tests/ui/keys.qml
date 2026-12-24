import QtQuick

// Every shortcut of Main.qml, with real key events, wherever the keys were going before.
Steps {
    id: t
    function box() { return all(i => i.placeholderText === "Procurar")[0] }
    function number() { return all(i => i.selectAll && i.width < 60 && i.visible)[0] }
    function press(key) { hand.keyClick(key, Qt.ControlModifier, 0) }
    function both(where, before) {
        return [
            [where, before, n => n > 3],
            [where + ": Ctrl+F", () => press(Qt.Key_F), n => box().activeFocus || (n > 15 && fail("the search box did not get the keys; focus: " + win.activeFocusItem))],
            [where + ": typing searches", () => { for (const c of "abc") hand.keyClickChar(c, Qt.NoModifier, 0) }, n => box().text === "abc" || (n > 15 && fail("typed: " + box().text))],
            [where + ": Ctrl+P", () => press(Qt.Key_P), n => win.printing || (n > 15 && fail("print did not open"))],
            [where + ": out", () => win.leavePrint(), () => !win.printing]
        ]
    }
    property real kept: 0
    function points() { return [] }
    // Pressed once; "check" must come true within a few frames.
    function key(name, press, check, why) { return [name, press, n => check() || (n > 60 && fail(why))] }
    function plain(k) { hand.keyClick(k, Qt.NoModifier, 0) }
    function many() { return !!win.reader && win.reader.hits.length > 1 }
    todo: both("just opened", () => {})
        .concat(both("page clicked", () => click(win.reader)))
        .concat(both("in the page number", () => number().forceActiveFocus()))
        .concat(both("prints list open", () => { win.queueOpen = true }))
        .concat([
            ["search a letter", () => { press(Qt.Key_F); hand.keyClickChar("a", Qt.NoModifier, 0); plain(Qt.Key_Return) }, () => many() && win.reader.hit === 0],
            key("F3 goes to the next one", () => plain(Qt.Key_F3), () => win.reader.hit === 1, "still at the first"),
            ["the first page", () => win.reader.go(0), () => win.reader.current === 0],
            key("PgDown", () => plain(Qt.Key_PageDown), () => win.reader.current === 1, "page did not go on"),
            key("PgUp", () => plain(Qt.Key_PageUp), () => win.reader.current === 0, "page did not go back"),
            key("Ctrl++", () => { kept = win.reader.percent(); press(Qt.Key_Plus) }, () => win.reader.percent() > kept, "no zoom"),
            key("Ctrl+=", () => { kept = win.reader.percent(); press(Qt.Key_Equal) }, () => win.reader.percent() > kept, "no zoom"),
            key("Ctrl+-", () => { kept = win.reader.percent(); press(Qt.Key_Minus) }, () => win.reader.percent() < kept, "no zoom"),
            key("Ctrl+0", () => press(Qt.Key_0), () => win.reader.mode === "whole", "not the whole page"),
            ["print and list open", () => { win.goPrint(); win.queueOpen = true }, () => win.printing && win.queueOpen],
            key("Escape closes the list first", () => plain(Qt.Key_Escape), () => !win.queueOpen && win.printing, "the list stays, or print went too"),
            ["Ctrl+W does not close a PDF being printed", () => press(Qt.Key_W), n => { if (win.docs.length !== 1) fail("it closed"); return n > 15 }],
            key("Escape leaves print", () => plain(Qt.Key_Escape), () => !win.printing, "still there"),
            ["print open", () => win.goPrint(), () => win.printing],
            key("Ctrl+F goes back to search", () => press(Qt.Key_F), () => !win.printing && box().activeFocus, "Ctrl+F did nothing on the print screen"),
            ["checking", () => enter(), () => win.printing && settled()],
            ["the keys wait for the check", () => { view.stage = 1; press(Qt.Key_F); press(Qt.Key_P); plain(Qt.Key_Escape) }, n => { if (!win.printing) fail("left during the check"); return n > 15 }],
            ["done", () => { view.stage = -1; win.leavePrint() }, () => !win.printing],
            // The launcher shows its own dialog, which the sandbox suite answers with another PDF.
            key("Ctrl+O", () => press(Qt.Key_O), () => win.guarded ? win.docs.length === 2 : win.chooser.visible, "no open dialog"),
            ["the dialog goes", () => win.chooser.close(), () => !win.chooser.visible],
            ["Ctrl+W", () => { kept = win.docs.length; press(Qt.Key_W) }, n => win.docs.length === kept - 1 || (n > 60 && fail("the PDF stays open"))],
            ["and all the others", () => { while (win.docs.length) win.closeTab(0) }, () => win.docs.length === 0],
            ["without a PDF the keys do nothing", () => { for (const k of [Qt.Key_F, Qt.Key_P, Qt.Key_W, Qt.Key_Plus, Qt.Key_0]) press(k); for (const k of [Qt.Key_F3, Qt.Key_PageDown, Qt.Key_Escape]) plain(k) }, n => { if (win.printing) fail("print opened"); return n > 10 }]
        ])
}
