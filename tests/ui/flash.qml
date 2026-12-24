import QtQuick

// While a setting changes, the previous sheet stays on screen until the next one is drawn.
Steps {
    id: t
    property int changes: 0
    readonly property var settings: [
        ["half turn", () => { view.rotate(); view.rotate() }],
        ["grey", () => view.grey = !view.grey],
        ["fit", () => { view.size = "fit"; view.rebuild(false) }],
        ["only page 2", () => view.typed = "2"],
        ["tick page 4", () => view.tick(3)],
        ["all pages", () => view.typed = view.everything()],
        ["next sheet", () => view.at = 1],
        ["paper", () => view.paperKey = "Letter"],
        ["other printer", () => view.chooseQueue(1)],
        ["printers again", () => view.setPrinters(printers())]
    ]
    function always() {
        if (now > 0 && !sheetSeen) return "the sheet is gone: " + colors.join(" ")
        if (view.front && view.opened.indexOf(view.front.look.key) < 0) return "the sheet on screen was closed"
        return ""
    }
    todo: [["the first sheet", () => { win.calm = true; enter(); view.setPrinters(printers()) }, () => sheetSeen]]
        .concat(settings.map(s => [s[0], s[1], n => n > 40 && settled() && view.opened.length === 1]))
        .concat([["changing quickly", () => {}, n => { if (n % 3 === 0 && changes < 60) settings[changes++ * 7 % settings.length][1](); return changes === 60 && settled() && view.opened.length === 1 }]])
}
