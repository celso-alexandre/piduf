import QtQuick

// A computer without printers still shows the page, says why it cannot print, and "Mais opções"
// is there only when it has something to show.
Steps {
    id: t
    readonly property Item more: find(view, "moreButton")
    readonly property Item scroller: find(view, "scroller")
    function full() {
        const p = paper("A4", 595.28, 841.89), both = [["a", "Um"], ["b", "Dois"]], options = {}
        for (const k of ["MediaType", "Duplex", "cupsPrintQuality", "InputSlot"]) options[k] = { "default": "a", choices: both }
        return [{ name: "a", info: "a", model: "Teste", device: "x", "default": true, ppd: "", paper: "A4", papers: [p], options: options }]
    }
    todo: [
        ["asked for real", () => { win.height = win.minimumHeight; win.goPrint() }, () => view.asked && view.printers.length === 0 && settled() && sheetSeen],
        ["it says so", () => {}, () => says("Este computador não tem impressora") && !!button("Adicionar impressora") && find(view, "caption").text === "A4 em pé, 100% do tamanho, colorida" || fail("not on screen")],
        ["nothing to print with", () => {}, () => !find(view, "printButton").enabled && !more.visible || fail("a button that does nothing")],
        ["a printer appears", () => view.setPrinters(full()), () => settled() && sheetSeen && more.visible && !says("não tem impressora") && find(view, "printButton").enabled],
        ["the options scroll into view", () => click(more), n => {
            const last = all(i => i.modelData && i.modelData[0] === "InputSlot")[0]
            if (!last || scroller.contentHeight <= scroller.height) return false
            const a = place4(last), b = place4(scroller)
            return n > 10 && a[1] >= b[1] && a[3] <= b[3] + 1
        }],
        ["and go away", () => view.toggleMore(), () => !says("Bandeja") && more.text === "Mais opções"]
    ]
}
