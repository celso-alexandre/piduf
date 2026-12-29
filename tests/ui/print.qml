import QtQuick

// Printing for real, to a pretend CUPS: progress, stopping halfway, and a sheet that is not the original.
Steps {
    id: t
    property var seen: []
    property var passes: []
    function printers() { const p = paper("A4", 595.28, 841.89); return ["piduf-teste-a", "piduf-teste-estraga", "piduf-teste-ocupada"].map((n, i) => ({ name: n, info: n, model: "Teste", device: "x" + i, "default": i === 0, ppd: decodeURIComponent(Qt.resolvedUrl("test.ppd").toString().replace("file://", "")), paper: "A4", papers: [p], options: {} })) }
    readonly property var jobs: JSON.parse(view.backend.queueJson || "{\"active\":[],\"done\":[]}")
    function note() {
        const p = view.progress
        if (!p || !view.checking) return
        if (!says("Conferindo ") || !says("página " + p.page + " de " + p.of)) fail("the progress is not on screen")
        if (seen.indexOf(p.pass + p.page) < 0) seen.push(p.pass + p.page)
    }
    function always() { note(); return "" }
    function send() { seen = []; click(find(view, "printButton")) }
    todo: [
        ["many pages", () => { enter(); view.setPrinters(printers()); view.typed = "1-24" }, () => settled() && view.ready && view.sheet.pages.length === 24],
        ["the count goes up", () => send(), () => view.progress && view.progress.pass === "original" && view.progress.page >= 3 && view.progress.of === 24 && seen.length >= 2, 3000],
        ["cancel", () => click(button("Cancelar")), () => !view.sending && settled()],
        ["back to the settings, nothing queued", () => view.backend.refreshQueue(), n => { if (view.sending) fail("it went on"); return n > 60 && view.ready && jobs.active.length === 0 && jobs.done.length === 0 }],
        ["print three", () => view.typed = "1-3", () => settled() && view.ready && view.sheet.pages.length === 3],
        ["news of an older print", () => { view.backend.step(JSON.stringify({ run: view.run - 1, step: 4, job: 9 })); view.backend.trouble(JSON.stringify({ run: view.run - 1, text: "Antigo." })) }, () => view.stage === -1 && view.problem === "" || fail("it was taken as its own")],
        ["until it ends", () => send(), () => view.stage === 4 && view.problem === "", 3000],
        ["both checks were told", () => {}, () => ["original", "cups"].every(p => seen.indexOf(p + "2") >= 0) || fail("seen: " + seen)],
        ["the job is listed", () => view.backend.refreshQueue(), () => jobs.done.length === 1 && jobs.done[0].title === "many.pdf" && jobs.done[0].state === "completed"],
        ["settings again", () => click(button("Mudar os ajustes")), () => !view.sending],
        ["another printer", () => view.chooseQueue(1), () => settled() && view.ready],
        ["the sheet is damaged before the check", () => send(), () => view.problem !== "", 3000],
        ["the page and the part are shown", () => {}, () => {
            if (!settled() || view.at !== 2 || view.stage !== 1) return false
            const mark = all(i => i.objectName === "mark")[0]
            if (!mark) return false
            if (!says("A página 3 sairia diferente do PDF original na área marcada.") || !says("Nada foi impresso.")) return fail("the reason is not on screen")
            // The missing picture of make.py: 123 points wide, 400 from the left, 70 from the top.
            const [x0, y0, x1, y1] = place4(mark), a = place(400, 70), b = place(523, 193)
            return x0 < a.x && y0 < a.y && x1 > b.x && y1 > b.y && x1 - x0 < (b.x - a.x) * 1.6 && y1 - y0 < (b.y - a.y) * 1.6 || fail("the mark is at " + place4(mark))
        }],
        ["no way to print it anyway", () => {}, () => ["Conferir de novo", "Voltar ao PDF", "Mudar os ajustes"].every(b => button(b)) && all(i => i.kind !== undefined && /mprimir/.test(i.text), view).length === 0],
        ["still nothing new in the queue", () => view.backend.refreshQueue(), n => n > 30 && jobs.active.length === 0 && jobs.done.length === 1],
        ["the mark goes with the problem", () => click(button("Mudar os ajustes")), () => !view.sending && all(i => i.objectName === "mark").length === 0],
        ["a busy printer", () => view.chooseQueue(2), () => settled() && view.ready],
        ["the job waits its turn, and the screen says so", () => send(), () => view.problem === "" && view.stage === 3 && view.waiting && says("Esperando a impressão anterior terminar."), 3000],
        ["then it prints", () => {}, () => view.problem === "" && view.stage === 4 && !view.waiting, 3000]
    ]
}
