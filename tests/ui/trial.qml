import QtQuick

// The whole printer test: the page goes out as any job, its scan is measured, and the print screen remembers
// the result for that printer, paper and settings only. In the sandbox the scans come from a pretend scanner.
Steps {
    id: t
    readonly property var trial: win.trial
    readonly property var jobs: JSON.parse(view.backend.queueJson || "{\"active\":[],\"done\":[]}")
    readonly property string folder: win.doc ? win.doc.path.replace(/[^/]*$/, "") : ""
    property int width: 0
    function printers() {
        const file = n => decodeURIComponent(Qt.resolvedUrl(n + ".ppd").toString().replace("file://", ""))
        const edge = Object.assign(paper("A4.Borderless", 595.28, 841.89), { left: 0, right: 0, top: 0, bottom: 0 })
        const make = (n, ppd, first) => ({ name: "piduf-teste-" + n, info: n, model: "Teste", device: "ipp://" + n, "default": first, ppd: file(ppd), paper: "A4", papers: [paper("A4", 595.28, 841.89), edge, paper("A3", 841.89, 1190.55)],
            options: { ColorModel: { "default": "RGB", choices: [["Gray", ""], ["RGB", ""]] }, cupsPrintQuality: { "default": "Normal", choices: [["Draft", ""], ["Normal", ""]] }, MediaType: { "default": "Stationery", choices: [["Stationery", ""], ["PhotographicGlossy", ""]] } } })
        return [make("urf", "urf", true), make("pdf", "test", false)]
    }
    function line() { return all(i => i.objectName === "testedText", view).map(i => i.text).join() }
    function press(name) { const b = all(i => i.kind !== undefined && i.text === name && i.enabled, win.testing ? trial : view); if (b.length !== 1) fail(b.length + " buttons say " + name); else click(b[0]) }
    // Whatever is on screen in the test, there is a way back.
    function always() {
        if (!win.testing) return ""
        const top = button("Voltar para Imprimir", find(win.contentItem, "printBar"))
        if (!top || !top.enabled) return "no way back on top"
        return button("Voltar para Imprimir", trial) || button("Cancelar", trial) ? "" : "no way out beside the drawing, step " + trial.step
    }
    function open() { press(line() === "Nunca testada" ? "Testar" : "Testar de novo") }
    function started() { return win.testing && trial.step === "start" && !!trial.sheet && says("Testar esta impressora", trial) }
    function paperSeen() { const i = all(i => i.objectName === "testExact" || i.source !== undefined && String(i.source).indexOf("image://pdf/sheet") === 0, trial); return i.length > 0 && i.some(p => p.status === Image.Ready && p.paintedWidth > 100) }
    function show(name) { trial.openFile(folder + name + ".png") }
    function result(state) { return trial.step === "result" ? trial.state4 === state || fail("it says " + JSON.stringify(trial.result)) : false }
    function says2(parts) { const gone = parts.filter(p => !says(p, trial)); return !gone.length || fail("not on screen: " + gone) }
    readonly property var scans: win.guarded ? [
        ["the scanner is found, and used after a yes", () => press("Já coloquei"), () => result("verified"), 4000]
    ] : [
        ["the image of a scan", () => show("right"), () => result("verified"), 4000]
    ]
    todo: [
        ["never tested", () => { enter(); view.setPrinters(printers()) }, () => settled() && line() === "Nunca testada"],
        ["art up to the edges, not answered", () => { view.losing = true }, () => !view.ready],
        ["start", () => open(), () => started() && paperSeen() && says2(["Vou imprimir uma folha de teste", "A4, Papel comum", "Normal"])],
        ["back on top", () => click(button("Voltar para Imprimir", find(win.contentItem, "printBar"))), () => !win.testing && settled() && view.typed === "1-4"],
        ["again, and Escape", () => { open(); hand.keyClick(Qt.Key_Escape, Qt.NoModifier, 0) }, n => n > 5 && !win.testing && win.printing && settled()],
        ["a paper no scanner takes", () => { view.paperKey = "A3" }, () => settled() && line() === "Nunca testada"],
        ["says so", () => open(), () => win.testing && says("Este papel não cabe no vidro do scanner.", trial) && !button("Imprimir folha de teste", trial).enabled],
        ["back", () => press("Voltar para Imprimir"), () => !win.testing],
        ["A4 again", () => { view.paperKey = "A4" }, () => settled()],
        ["start", () => open(), () => started()],
        ["print the page", () => press("Imprimir folha de teste"), () => trial.step === "place", 3000],
        ["what to do is on screen", () => {}, () => find(trial, "glass").visible && says2(["Ponha a folha no scanner", "lado impresso para baixo", "folga de uns 3 mm", "verso em branco para cima"]) && !!button("Já coloquei", trial) && !!button("Abrir uma imagem escaneada", trial)]
    ].concat(scans).concat([
        ["the result says how exact it is", () => {}, () => says2(["Conferida", "100%", "Certa", "Só falta a margem da impressora, 3 mm", "pode errar 0,5% no tamanho e 0,5 mm na posição", "Vale para A4, Papel comum, qualidade normal"]) && !says("visor")],
        ["the print screen remembers", () => press("Voltar para Imprimir"), () => settled() && line() === "Conferida"],
        ["colour and copies do not matter", () => { view.grey = true; view.copies = 3 }, n => n > 20 && line() === "Conferida"],
        ["another paper type does", () => view.setPick("MediaType", "PhotographicGlossy"), n => line() === "Mudou desde o teste"],
        ["so does the quality", () => { view.setPick("MediaType", "Stationery"); view.setPick("cupsPrintQuality", "Draft") }, () => line() === "Nunca testada"],
        ["and paper without a border", () => { view.setPick("cupsPrintQuality", "Normal"); view.paperKey = "A4.Borderless" }, () => settled() && line() === "Nunca testada"],
        ["and the printer", () => { view.paperKey = "A4"; view.chooseQueue(1) }, () => settled() && line() === "Nunca testada"],
        ["back to the first one", () => view.chooseQueue(0), () => settled() && line() === "Conferida"],
        ["test again", () => open(), () => started()],
        ["the page already printed can be used", () => press("Já tenho a folha deste teste"), () => trial.step === "place"]
    ]).concat(win.guarded ? [
        ["an image from the dialog", () => press("Abrir uma imagem escaneada"), () => result("verified"), 4000]
    ] : [
        ["a small print", () => show("small"), () => result("wrong"), 4000],
        ["says how small", () => {}, () => says2(["Saiu errada", "97% do tamanho", "9,7 cm no papel", "pode sair do mesmo jeito", "A conta usa a resolução escrita na imagem, 300 dpi", "o certo é até a linha"]) && !says("visor")],
        ["the drawing is smaller too", () => {}, () => Math.abs(find(trial, "testArt").transform[0].xScale - 0.97) < 0.004],
        ["remembered as wrong", () => press("Voltar para Imprimir"), () => settled() && line() === "Saiu errada no teste"],
        ["another page", () => open(), () => started()],
        ["printed", () => press("Imprimir folha de teste"), () => trial.step === "place" && trial.page === trial.sheet.id, 3000],
        ["lying on the glass", () => show("lying"), () => trial.step === "ask", 4000],
        ["asks how the sheet lies", () => {}, () => says2(["A folha está em pé ou deitada no vidro?", "Só pela imagem não dá para saber"])],
        ["lying: not measured", () => press("Deitada"), () => result("unmeasured") && says2(["Não consegui medir", "Coloque a folha em pé"])],
        ["scan again", () => press("Escanear de novo"), () => trial.step === "place"],
        ["the same image", () => show("lying"), () => trial.step === "ask", 4000],
        ["standing: a sideways print, not proven", () => press("Em pé"), () => result("wrong") && says2(["Parece que saiu deitada", "A imagem sozinha não prova isso"])],
        ["never a pass", () => press("Voltar para Imprimir"), () => settled() && line() === "Saiu errada no teste"],
        ["the other printer", () => view.chooseQueue(1), () => settled() && line() === "Nunca testada"],
        ["start there", () => open(), () => started()],
        ["it takes a PDF", () => press("Imprimir folha de teste"), () => trial.step === "place", 3000],
        ["no image there", () => trial.openFile(folder + "pattern.pdf"), () => result("unmeasured") && says2(["Não consegui medir", "Isso não quer dizer que a impressora esteja errada."]), 4000],
        ["a file that is no image", () => trial.openFile(folder + "bus.conf"), () => result("failed"), 1000],
        ["a scanner without the launcher", () => press("Escanear de novo"), () => trial.step === "place"],
        ["fails in words", () => press("Já coloquei"), () => result("failed") && says2(["Não consegui escanear"])],
        ["the right one", () => show("right"), () => result("verified"), 4000],
        ["remembered", () => press("Voltar para Imprimir"), () => settled() && line() === "Conferida" && view.tested.pdf === true]
    ]).concat([
        ["buttons fit and stay in the window", () => { if (win.testing) trial.leave(); width = 0 }, () => !win.testing && settled()],
        ["on every step", () => { open(); win.width = win.minimumWidth; win.height = win.minimumHeight }, n => {
            if (width === 0 && !started()) return false
            const states = [["start"], ["printing"], ["place"], ["choose"], ["scan"], ["ask"]].concat(["verified", "position", "incomplete", "wrong", "unmeasured", "failed"].map(s => ["result", s]))
            if (n % 4) return false
            if (width > 0) {
                for (const b of all(i => i.kind !== undefined, trial)) { const p = place4(b); if (p[0] < 0 || p[2] > win.width || p[3] > win.height || b.width < b.implicitWidth - 1) return fail(b.text + " is cut at " + p + ", " + states[width - 1]) }
                if (width === states.length) return true
            }
            const [step, state] = states[width++]
            trial.problem = step === "place" ? "A impressão parou." : ""
            trial.scanners = [{ name: "a", label: "Um" }, { name: "b", label: "Outro" }]
            trial.result = state ? { state: state, title: "", text: "x", rows: [] } : null
            trial.step = step
            return false
        }],
        ["every page came out", () => { trial.step = "start"; view.backend.refreshQueue() }, n => { if (n % 50 === 0) view.backend.refreshQueue(); return jobs.active.length === 0 && jobs.done.length > 0 }, 1000]
    ])
}
