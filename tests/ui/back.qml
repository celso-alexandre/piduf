import QtQuick

// Every way out of the print screen is on screen and works, except while the check runs.
Steps {
    id: t
    readonly property var tabs: all(i => i.modelData && i.modelData.path !== undefined && i.on !== undefined && i.height === 38)
    function printing() { return win.printing && settled() }
    function out(name, action) {
        return [["print, then " + name, () => enter(), printing], [name, action, () => !win.printing || fail("still printing")]]
    }
    function stay(stage) { return ["no way out at stage " + stage, () => {
        view.stage = stage
        click(tabs[0]); click(tabs[1])
        click(all(i => i.text === "×")[0])
        click(button("Voltar ao PDF", find(win.contentItem, "printBar")))
        win.leavePrint(); win.openMany("[\"/nothing\"]"); win.close()
    }, n => {
        if (!win.printing || !win.visible || win.tab !== 0 || win.docs.length !== 2) fail("it left during the check")
        if (button("Voltar ao PDF", view) || !button("Cancelar", view)) fail("wrong buttons")
        return n > 20
    }] }
    todo: [["two files", () => { win.open(win.doc.path.replace("pages.pdf", "turn.pdf")); win.tab = 0 }, () => win.docs.length === 2 && tabs.length === 2]]
        .concat(out("the other tab", () => click(tabs[1])))
        .concat([["that file is shown", () => {}, () => win.tab === 1 || fail("tab " + win.tab)], ["first file", () => click(tabs[0]), () => win.tab === 0]])
        .concat(out("the same tab", () => click(tabs[0])))
        .concat(out("Voltar ao PDF", () => click(button("Voltar ao PDF"))))
        .concat(out("Cancelar", () => click(button("Cancelar"))))
        .concat([["print once more", () => enter(), printing], stay(0), stay(1), stay(2)])
        .concat([["a problem opens the way", () => view.problem = "Teste.", () => !!button("Voltar ao PDF", view)], ["so does the end of the check", () => { view.problem = ""; view.stage = 3 }, () => !!button("Voltar ao PDF", view)], ["out", () => click(button("Voltar ao PDF", view)), () => !win.printing]])
}
