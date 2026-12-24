import QtQuick

// The desktop asks for less motion: the art changes sides without moving.
Steps {
    function picture() { return find(view.front, "picture") }
    function always() { return now > 1 && view.front && picture().rotation !== 0 ? "the picture turns" : "" }
    todo: [["the desktop is asked", () => enter(), () => win.calm && settled()]]
        .concat([90, 180, 270, 0].map(a => ["turn to " + a, () => click(find(view, "turnButton")), () => settled() && view.sheet.turned % 360 === a]))
}
