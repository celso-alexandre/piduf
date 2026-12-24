import QtQuick

// Dark, light and the system's choice change everything but the page, which stays white.
Steps {
    id: t
    property real since: 0
    function points() {
        const y = win.height / 2
        return [win.printing ? desk.mapToItem(null, desk.width / 2, desk.height / 2) : place(297.5, 421), Qt.point(win.printing ? 250 : 190, y), Qt.point(400, 100)]
    }
    function looks(dark) { return () => colors[0] === "ffffffff" && colors[1] === (dark ? "ff12171b" : "ffc9d2d9") && colors[2] === (dark ? "ff1f262c" : "ffffffff") }
    function pick(name, dark) { return [["open the menu", () => { if (!says("Tema")) click(button("Mais")) }, () => says("Tema")], [name, () => click(button(name)), looks(dark)]] }
    // The desktop of portal.py changes between light and dark all the time.
    function stays(dark) { return ["the system does not matter", () => { since = Date.now() }, n => { if (!looks(dark)()) fail("it followed the system"); return n > 1 && Date.now() - since > 700 }] }
    function round() {
        return [].concat(pick("Escuro", true), [stays(true)], pick("Claro", false), [stays(false)], pick("Igual ao sistema", true),
            [["the system goes light", () => {}, looks(false)], ["and dark", () => {}, looks(true)]])
    }
    todo: round().concat([["print screen", () => { enter(); view.setPrinters(printers()) }, () => settled()]]).concat(round())
}
