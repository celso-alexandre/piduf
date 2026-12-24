import QtQuick

// Whatever the order of the changes, a valid choice of pages always ends in a sheet.
Steps {
    id: t
    property string kept: ""
    readonly property bool bare: !view.sheet && !sheetSeen
    function pages(list) { return n => shows(list[0]) && view.sheet.pages.map(p => p.page).join() === list.join() }
    todo: [
        ["no printers yet", () => enter(), pages([1, 2, 3, 4])],
        ["printers arrive during a build", () => { view.typed = "2"; Qt.callLater(() => view.setPrinters(printers())) }, pages([2])],
        ["nothing ticked", () => view.tick(1), n => n > 30 && bare],
        ["one ticked again", () => view.tick(1), pages([2])],
        ["the same page after nothing", () => { view.typed = ""; view.typed = "2" }, pages([2])],
        ["a change is waiting", () => view.typed = "3", n => n > 3],
        ["nothing ticked while waiting", () => view.typed = "", n => { if (view.sheet) fail("a sheet nobody asked for"); return n > 60 && bare }],
        ["fast clicks", () => {}, n => { view.typed = ["1-4", "", "1", "2", "", "3"][n % 6]; return n === 65 }],
        ["after fast clicks", () => {}, pages([3])],
        ["pages that do not exist", () => view.typed = "9", n => view.error !== "" && bare],
        ["pages corrected", () => view.typed = "4", pages([4])],
        ["paper changed", () => view.paperKey = "Letter", n => shows(4) && view.sheet.version === view.version],
        ["leaving during a change", () => { view.typed = "1"; win.leavePrint() }, n => { if (view.sheet) fail("a sheet was built after leaving"); return n > 60 }],
        ["coming back", () => enter(), pages([1, 2, 3, 4])],
        ["leaving and coming back at once", () => { view.typed = "1"; win.leavePrint(); enter() }, pages([1, 2, 3, 4])],
        ["printers arrive while printing", () => { kept = view.sheet.key; view.stage = 0; view.setPrinters(printers().slice(1)) }, n => { if (!view.sheet || view.sheet.key !== kept) fail("the sheet being printed was replaced"); return n > 60 }],
        ["printing is over", () => view.stage = -1, n => view.printers.length === 1 && shows(1) && view.sheet.version === view.version]
    ]
}
