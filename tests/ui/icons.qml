import QtQuick

// The arrow of "Largura" points sideways and the one of "Página inteira" up and down, in the pixels of the window.
Steps {
    id: t
    property Item icon: null
    // Every half pixel of the icon and of a little room around it.
    readonly property int most: 48
    function points() {
        const out = []
        if (icon) for (let y = 0; y < most; y++) for (let x = 0; x < most; x++) out.push(icon.mapToItem(null, x / 2 - 2, y / 2 - 2))
        return out
    }
    function shape() {
        if (colors.length !== most * most) return null
        const back = colors[0]
        let [x0, x1, y0, y1] = [most, -1, most, -1]
        for (let i = 0; i < colors.length; i++) if (colors[i] !== back) {
            const x = i % most, y = Math.floor(i / most)
            x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y)
        }
        return [(x1 - x0 + 1) / 2, (y1 - y0 + 1) / 2]
    }
    function look(name) { icon = all(i => i.name === name && i.paths !== undefined, win.contentItem)[0] || null }
    todo: [
        ["the button of the width", () => look("width"), n => n > 5 && !!icon],
        ["it is wider than tall", () => {}, () => { const s = shape(); return !!s && (s[0] > s[1] * 1.2 && s[0] > 14 && s[1] > 8 || fail("it is " + s[0] + " wide and " + s[1] + " tall")) }],
        ["the button of the whole page", () => look("whole"), n => n > 5 && !!icon],
        ["it is taller than wide", () => {}, () => { const s = shape(); return !!s && (s[1] > s[0] * 1.2 || fail("it is " + s[0] + " wide and " + s[1] + " tall")) }]
    ]
}
