import QtQuick

// "Girar" turns the art clockwise on a sheet that stays, for a standing and a lying page.
Steps {
    id: t
    // The red mark of turn.pdf, from the middle of the page, right and down, at each turn.
    readonly property var spots: [[-80, -60], [60, -80], [80, 60], [-60, 80]]
    readonly property Item turnButton: find(view, "turnButton")
    readonly property string caption: find(view, "caption").text
    property var shape: []
    property real last: 0
    property int moved: 0
    function points() {
        const lying = view.sheet && view.sheet.pages[view.at].rotated, k = Math.min(desk.width / (lying ? 841.89 : 595.28), desk.height / (lying ? 595.28 : 841.89))
        return spots.map(s => desk.mapToItem(null, desk.width / 2 + s[0] * k, desk.height / 2 + s[1] * k))
    }
    function red(c) { return c === "ffcc0000" }
    function picture() { return find(view.front, "picture") }
    // At rest the window shows the sheet file, unturned, with the mark at that corner only.
    function rests(quarter) { return settled() && picture().rotation === 0 && view.angle === view.turned && colors.every((c, i) => red(c) === (i === quarter)) && colors.every(c => red(c) || c === "ffffffff") }
    function always() {
        if (now < 2) return ""
        if (!view.front) return "the sheet is gone"
        const s = [view.front.x, view.front.y, view.front.width, view.front.height].map(Math.round).join()
        const kind = view.front.look.rotated ? 1 : 0
        if (shape[kind] === undefined) shape[kind] = s
        if (shape[kind] !== s || (view.front.width > view.front.height) !== view.front.look.rotated) return "the sheet moved: " + shape[kind] + " to " + s
        if (view.angle < last) return "it turned back"
        // What is drawn is the art at that angle: positive is clockwise.
        if (Math.abs(view.front.look.turned + picture().rotation - view.angle) > 0.01) return "the picture is at " + picture().rotation
        if (view.angle > last && view.angle < view.turned) moved++
        last = view.angle
        return ""
    }
    function turn(quarter, text) {
        return [
            ["turn to " + quarter * 90, () => { moved = 0; click(turnButton) }, n => rests(quarter) && caption === text],
            ["seen moving to " + quarter * 90, () => {}, () => moved > 0 || fail("no animation")]
        ]
    }
    function round(sheet, small) {
        return [].concat(
            turn(1, "A4 " + sheet + ", girada 90°, 100% do tamanho, colorida"),
            [["the size is asked", () => {}, () => says("A página é maior que a folha") && says("Encolher para 69%") && !view.ready],
             ["shrink", () => click(all(i => i.modelData && i.modelData[0] === "fit" && i.choose)[0]), () => settled() && view.ready && caption === "A4 " + sheet + ", girada 90°, 69% do tamanho, colorida"]],
            turn(2, "A4 " + sheet + ", girada 180°, 100% do tamanho, colorida"),
            [["the size is asked anew", () => {}, () => view.size === "" && !says("A página é maior")]],
            turn(3, "A4 " + sheet + ", girada 270°, 100% do tamanho, colorida"),
            turn(0, "A4 " + sheet + ", 100% do tamanho, colorida"))
    }
    // A busy computer may draw nothing for longer than the real animation lasts, so after a look at its length it is slowed down.
    todo: [["the art turns fast", () => {}, () => view.spinTime === 250 || fail("it takes " + view.spinTime + " ms")], ["one page only", () => { view.spinTime = 1500; enter(); view.setPrinters(printers()); view.typed = "1" }, () => rests(0) && turnButton.visible && turnButton.text === "Girar" && !button("Próxima folha") && !!button("Girar 90 graus no sentido horário")]]
        .concat(round("em pé"))
        .concat([["both pages", () => view.typed = "1-2", () => settled() && view.sheet.pages.length === 2 && !!button("Próxima folha")], ["the lying page", () => view.at = 1, () => rests(0)]])
        .concat(round("deitada"))
        .concat([
            ["three fast clicks", () => { for (let i = 0; i < 3; i++) click(turnButton) }, () => rests(3)],
            ["the other page turned too", () => view.at = 0, () => rests(3)],
            ["not while sending", () => { view.stage = 1; click(turnButton) }, n => { if (view.turn !== 270 || turnButton.enabled) fail("it turned while sending"); return n > 20 }]
        ])
}
