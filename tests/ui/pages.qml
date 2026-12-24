import QtQuick

// Ticks, numbers and buttons always say the same pages, and the preview has those pages only.
Steps {
    id: t
    readonly property Item field: all(i => i.placeholderText === "1-3, 5")[0] || null
    function points() { return [desk.mapToItem(null, desk.width / 2, desk.height / 2)] }
    function cells() { return all(i => i.thumb !== undefined && i.index !== undefined, view) }
    function type(text) { field.forceActiveFocus(); field.selectAll(); for (const c of text) hand.keyClickChar(c, Qt.NoModifier, 0) }
    // Page n of pages.pdf is red with n steps of 40 in green.
    function drawn(n) { return colors[0] === "ffff" + (n * 40).toString(16).padStart(2, "0") + "00" }
    function agree(text, pages, all4, one) {
        return () => settled() && view.typed === text && field.text === text && view.sheet.pages.map(p => p.page).join() === pages.join()
            && cells().every(c => c.Accessible.checked === (pages.indexOf(c.index + 1) >= 0)) && button("Todas").on === all4 && button("Só a atual").on === one
    }
    function leaf(pages) {
        const out = [["back to the first sheet", () => view.at = 0, () => drawn(pages[0])]]
        for (let i = 1; i < pages.length; i++) out.push(["sheet " + (i + 1), () => click(button("Próxima folha")), () => drawn(pages[i]) && says("Folha " + (i + 1) + " de " + pages.length)])
        out.push(["no more sheets", () => {}, () => pages.length === 1 ? !button("Próxima folha") : !button("Próxima folha").enabled])
        return out
    }
    todo: [["all pages", () => { win.height = 1100; enter(); view.setPrinters(printers()) }, agree("1-4", [1, 2, 3, 4], true, false)]]
        .concat(leaf([1, 2, 3, 4]))
        .concat([["untick page 2", () => click(cells().find(c => c.index === 1)), agree("1, 3-4", [1, 3, 4], false, false)]])
        .concat(leaf([1, 3, 4]))
        .concat([["type 2-3", () => type("2-3"), agree("2-3", [2, 3], false, false)]])
        .concat(leaf([2, 3]))
        .concat([["only the current", () => click(button("Só a atual")), agree("3", [3], false, true)]])
        .concat(leaf([3]))
        .concat([["tick page 1", () => click(cells().find(c => c.index === 0)), agree("1, 3", [1, 3], false, false)],
                 ["Todas", () => click(button("Todas")), agree("1-4", [1, 2, 3, 4], true, false)]])
}
