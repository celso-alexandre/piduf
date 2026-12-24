import QtQuick
import QtQuick.Shapes

Shape {
    id: icon
    property string name
    property color color: Theme.ink
    readonly property var paths: ({
        open: "M2 16V4.5h5.5l2 2.5H18v9z",
        print: "M5.5 7V2.5h9V7M5.5 14H3V7h14v7h-2.5M5.5 11.500h9v6h-9z",
        sheets: "M6.5 2.5h7L17 6v8.5H6.5zM3.5 6v11.5H13M9.500 8h4.5M9.500 11h4.5",
        whole: "M5 2.5h10v15H5zM10 5.500v9M8 7.500l2-2 2 2M8 12.500l2 2 2-2",
        width: "M2 4v12M18 4v12M5 10h10M8 7l-3 3 3 3M12 7l3 3-3 3",
        back: "M12 4l-6 6 6 6",
        turn: "M16.5 10a6.5 6.5 0 1 1-2-4.7L16.5 7.2M16.5 3v4.2h-4.2",
        tick: "M4.500 10.500l3.500 3.500 7.500-8",
        menu: "M10 4h.01M10 10h.01M10 16h.01"
    })
    width: 20
    height: 20
    preferredRendererType: Shape.CurveRenderer
    ShapePath {
        strokeColor: icon.color
        strokeWidth: icon.name === "menu" || icon.name === "tick" ? 3 : 1.7
        fillColor: "transparent"
        capStyle: ShapePath.RoundCap
        joinStyle: ShapePath.RoundJoin
        PathSvg { path: icon.paths[icon.name] || "" }
    }
}
