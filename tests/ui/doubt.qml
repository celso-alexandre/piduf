import QtQuick

// A page with something missing and a page without a size are named before printing, and print only
// after the user agreed, whether it shows with the sheet or only in the check.
Steps {
    id: t
    readonly property var jobs: JSON.parse(view.backend.queueJson || "{\"active\":[],\"done\":[]}")
    readonly property string damaged: "A página 2 está danificada"
    readonly property string unsized: "A página 3 não diz o tamanho dela"
    function printers() { return [{ name: "piduf-teste-a", info: "a", model: "Teste", device: "x", "default": true, ppd: decodeURIComponent(Qt.resolvedUrl("test.ppd").toString().replace("file://", "")), paper: "A4", papers: [paper("A4", 595.28, 841.89)], options: {} }] }
    function anyway() { return all(i => i.kind !== undefined && i.text === "Imprimir assim mesmo") }
    function go() { return find(view, "printButton") }
    function hold(n) { if (view.sending) fail("it prints without an answer"); return n > 20 }
    todo: [
        ["the reader says that a size is missing", () => {}, () => says(unsized)],
        ["the first page alone", () => { enter(); view.setPrinters(printers()); view.typed = "1" }, () => settled() && view.sheet.pages.length === 1 && view.ready && anyway().length === 0 && !says("danificada")],
        ["all pages", () => view.typed = "1-3", () => settled() && view.sheet.pages.length === 3 && says(damaged) && says(unsized) && says("Carta, 216 x 279 mm") && says("Falta responder ao aviso") && anyway().length === 2],
        ["small for the paper", () => { view.size = "fit"; view.rebuild(false) }, () => settled() && view.sheet.pages[0].scale !== 1],
        ["no answer, no print", () => { if (go().enabled) fail("the button is ready"); click(go()) }, n => hold(n)],
        ["one answer is not enough", () => click(anyway()[0]), n => hold(n) && (!view.ready || fail("it is ready"))],
        ["both", () => click(anyway()[1]), () => view.ready && !says("Falta responder")],
        ["taken back", () => click(anyway()[0]), () => !view.ready],
        ["and given again", () => click(anyway()[0]), () => view.ready],
        ["print", () => click(go()), () => view.stage === 4 && view.problem === "", 3000],
        ["settings", () => click(button("Mudar os ajustes")), () => !view.sending],
        // As if only the check had found it.
        ["found by the check", () => { view.accepted = [3]; view.sheet = Object.assign({}, view.sheet, { notes: [] }) }, () => view.ready],
        ["it stops", () => click(go()), () => view.problem !== "", 3000],
        ["says why and shows the page", () => {}, () => settled() && view.at === 1 && says(damaged) && says("Nada foi impresso.") && !says("página 3") && !button("Conferir de novo") && !!button("Voltar ao PDF", view) && anyway().length === 1],
        ["nothing new in the queue", () => view.backend.refreshQueue(), n => n > 30 && jobs.active.length === 0 && jobs.done.length === 1],
        ["print it anyway", () => click(anyway()[0]), () => view.stage === 4 && view.problem === "", 3000],
        ["it printed", () => view.backend.refreshQueue(), () => jobs.done.length === 2],
        ["another start asks again", () => { win.leavePrint(); enter() }, () => settled() && !view.ready && says(damaged)]
    ]
}
