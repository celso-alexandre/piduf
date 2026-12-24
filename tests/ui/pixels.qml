import QtQuick

// Queues that take finished page images get them, the sheet at rest shows those pixels, and the
// others get the PDF. run.py looks at what the pretend CUPS received.
Steps {
    id: t
    readonly property var jobs: JSON.parse(view.backend.queueJson || "{\"active\":[],\"done\":[]}")
    property var passes: []
    function printers() {
        const make = (n, file, i) => ({ name: "piduf-teste-" + n, info: n, model: "Teste", device: "x" + i, "default": i === 0, ppd: decodeURIComponent(Qt.resolvedUrl(file).toString().replace("file://", "")), paper: "A4", papers: [paper("A4", 595.28, 841.89)],
            options: { ColorModel: { "default": "RGB", choices: [["Gray", ""], ["RGB", ""]] }, cupsPrintQuality: { "default": "Normal", choices: [["Normal", ""], ["High", ""]] } } })
        return [make("urf", "urf.ppd", 0), make("pwg", "pwg.ppd", 1), make("pdf", "test.ppd", 2), make("troca", "urf.ppd", 3)]
    }
    function exact() { return find(view.front, "exact") }
    function rests() { return settled() && view.ready && view.finished !== "" && exact().visible && exact().source.toString() === view.finished && sheetSeen }
    function always() {
        const p = view.progress
        if (p && view.checking) {
            if (passes.indexOf(p.pass) < 0) passes.push(p.pass)
            if (p.pass === "pixels" && !says("Desenhando para a impressora, página " + p.page + " de " + p.of)) return "the progress is not on screen"
        }
        return ""
    }
    function send() { passes = []; click(find(view, "printButton")) }
    function done(n, title) { return () => { view.backend.refreshQueue(); return jobs.done.length === n && says(title) } }
    function prints(name, wanted) {
        return [["print on " + name, () => send(), () => view.stage === 4 && view.problem === "", 3000],
                [name + ": the passes", () => {}, () => passes.join() === wanted || fail("passes: " + passes)],
                [name + ": settings again", () => click(button("Mudar os ajustes")), () => !view.sending]]
    }
    todo: [
        ["three pages, two copies", () => { enter(); view.setPrinters(printers()); view.typed = "1-3"; view.copies = 2 }, () => settled() && view.sheet.pages.length === 3],
        ["the pixels of the printer are on screen", () => {}, () => rests()],
        ["another page", () => view.at = 1, () => rests() && view.finished.indexOf("/1/") > 0],
        ["turned", () => click(find(view, "turnButton")), () => settled() && view.finished !== "" && exact().visible],
        ["and back", () => { for (let i = 0; i < 3; i++) click(find(view, "turnButton")) }, () => view.turn === 0 && rests()],
        ["without colour they are others", () => { t.passes = [view.finished]; view.grey = true }, () => rests() && view.finished !== t.passes[0] && view.finished.indexOf("/pg/") > 0],
        ["with colour again", () => view.grey = false, () => rests()]
    ].concat(prints("urf", "original,pixels,cups"))
        .concat([["the list counts the copies", () => { view.showQueue() }, n => { view.backend.refreshQueue(); return jobs.done.length === 1 && jobs.done[0].copies === "2" && jobs.done[0].sheets === 3 || n > 390 && fail(JSON.stringify(jobs)) }],
            ["pwg", () => { win.queueOpen = false; view.chooseQueue(1) }, () => rests()]])
        .concat(prints("pwg", "original,pixels,cups"))
        .concat([["a queue without page images", () => view.chooseQueue(2), n => settled() && view.ready && n > 60 && (view.finished === "" && !exact().visible || fail("it shows pixels nobody gets"))]])
        .concat(prints("pdf", "original,cups"))
        .concat([["a queue that takes them for something else", () => view.chooseQueue(3), () => rests()]])
        .concat(prints("troca", "original,pixels,cups"))
        .concat([["all are listed", () => view.backend.refreshQueue(), () => jobs.done.length === 5 && jobs.active.length === 0]])
}
