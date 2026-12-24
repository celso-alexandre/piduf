import QtQuick
import QtQuick.Shapes

// The scanner seen from the front, with the test page on its glass.
Item {
    id: glass
    property bool scanning: false
    property bool calm: false
    // The gap goes to the corner across from the marked one.
    property bool far: false
    property bool crooked: false
    readonly property real k: Math.min(width / 640, height / 600, 1)
    Accessible.role: Accessible.Graphic
    Accessible.name: scanning ? "O scanner está lendo a folha" : crooked ? "Folha torta e saindo para fora do vidro" : "Folha no vidro do scanner, com o lado impresso para baixo e uma folga de uns 3 milímetros do canto " + (far ? "oposto ao marcado" : "marcado")

    component Drawn: Shape {
        id: drawn
        property string path
        property color fill: "transparent"
        property color line: "#5f6e7a"
        property real thick: 1
        preferredRendererType: Shape.CurveRenderer
        ShapePath { fillColor: drawn.fill; strokeColor: drawn.line; strokeWidth: drawn.thick; capStyle: ShapePath.RoundCap; joinStyle: ShapePath.RoundJoin; PathSvg { path: drawn.path } }
    }
    component Label: Text { horizontalAlignment: Text.AlignHCenter; color: "#41525f" }

    Item {
        width: 640
        height: 600
        anchors.centerIn: parent
        scale: glass.k
        Drawn { path: "M40 8h560a14 14 0 0 1 14 14v96H26V22A14 14 0 0 1 40 8z"; fill: "#e6eaed"; thick: 2 }
        Drawn { path: "M46 28h548v74H46z"; fill: "#ffffff"; line: "#9aa8b3" }
        Label { x: 46; width: 548; y: 54; font.pixelSize: 18; text: glass.scanning ? "tampa fechada" : "tampa aberta" }
        Drawn { path: "M26 122h588v450a18 18 0 0 1-18 18H44a18 18 0 0 1-18-18z"; fill: "#39434b"; line: "#20282e"; thick: 2 }
        Drawn { path: "M54 150h532v394H54z"; fill: "#a9bcc8"; line: "#14222d"; thick: 2 }
        Item {
            x: 55
            y: 151
            width: 530
            height: 392
            clip: true
            Item {
                x: (glass.far ? 24 : 12) + (glass.crooked ? 96 : 0)
                y: (glass.far ? 30 : 12) + (glass.crooked ? 40 : 0)
                width: 492
                height: 348
                rotation: glass.crooked ? -9 : 0
                Drawn { path: "M0 0h492v348H0z"; fill: "#ffffff" }
                Drawn { visible: !glass.crooked; path: "M492 348v-52l-52 52z"; fill: "#dfe6ea" }
                Drawn { visible: !glass.crooked; path: "M452 340l32-32M464 343l23-23"; line: "#14222d"; thick: 2 }
                Label { visible: !glass.scanning; width: 492; y: 134; font { pixelSize: 24; bold: true } color: "#14222d"; text: "verso em branco para cima" }
                Label { visible: !glass.scanning; width: 492; y: 170; font.pixelSize: 19; text: "o lado impresso fica no vidro" }
            }
            Item {
                id: beam
                objectName: "beam"
                visible: glass.scanning
                x: 240
                width: 44
                height: 392
                Rectangle { width: 44; height: 392; color: "#73fff6c9" }
                Rectangle { x: 14; width: 16; height: 392; color: "#fff6c9" }
                SequentialAnimation on x {
                    running: glass.scanning && glass.visible && !glass.calm
                    loops: Animation.Infinite
                    NumberAnimation { from: 0; to: 486; duration: 2400 }
                    NumberAnimation { from: 486; to: 0; duration: 2400 }
                }
            }
        }
        Drawn { visible: !glass.scanning; path: "M54 150l26 0M54 150l0 26"; line: "#c24a00"; thick: 5 }
        Item {
            visible: !glass.scanning && !glass.crooked
            Drawn { path: glass.far ? "M578 536L528 486" : "M63 159L112 208"; line: "#c24a00"; thick: 2 }
            Rectangle {
                x: glass.far ? 296 : 104
                y: glass.far ? 434 : 204
                width: 232
                height: 56
                radius: 6
                color: "#14222d"
                Text { x: 12; y: 6; font { pixelSize: 17; bold: true } color: "#ffffff"; text: "folga de uns 3 mm" }
                Text { x: 12; y: 29; font.pixelSize: 15; color: "#ffffff"; text: glass.far ? "do canto oposto ao da marca" : "do canto com a marca" }
            }
        }
    }
}
