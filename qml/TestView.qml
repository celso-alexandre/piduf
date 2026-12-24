import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import QtQuick.Layouts

// The printer test: print a page of marks, put it on the scanner, read the result.
RowLayout {
    id: view
    required property var backend
    property bool guarded: false
    property bool calm: false
    // From the print screen: printer, paper and options, and the same in words.
    property var setup: null
    property string printerText: ""
    property string paperText: ""
    property string qualityText: ""
    // start, printing, place, choose, scan, ask, result
    property string step: "start"
    property var sheet: null
    // The number on the page being measured.
    property real page: -1
    property int run: 0
    property int printRun: 0
    property string problem: ""
    property var result: null
    property var scanners: []
    property bool image: false
    property bool far: false
    property string finished: ""
    readonly property bool checking: step === "printing"
    readonly property string state4: result ? result.state : ""
    readonly property bool unread: state4 === "unmeasured" || state4 === "failed"
    signal back
    spacing: 0

    // Below zero, so that the print screen never takes this news for its own.
    function next() { view.run = Math.min(view.run, view.printRun) - 1; return view.run }
    function start() {
        drop()
        step = "start"; problem = ""; result = null; far = false; page = -1
        backend.prepareTest(next(), JSON.stringify(setup))
    }
    function drop() {
        backend.unfinish()
        finished = ""
        if (sheet) backend.closeFile(sheet.key)
        sheet = null
    }
    function request() { return { run: printRun, sheet: sheet.key, title: "Teste da impressora", queue: setup.queue, ppd: setup.ppd, paper: setup.paper.key, copies: 1, options: setup.options, accepted: [], test: { id: sheet.id, setup: setup } } }
    function send() {
        problem = ""
        page = sheet.id
        step = "printing"
        printRun = next()
        backend.print(JSON.stringify(request()))
    }
    function stop() {
        if (step === "printing") backend.cancelPrint(printRun)
        if (step === "scan" || step === "choose") { backend.cancelScan(run); next() }
    }
    function leave() { stop(); printRun = next(); drop(); back() }
    function place(again) { problem = ""; far = again; result = null; step = "place" }
    function find() { image = false; step = "scan"; scanners = []; backend.findScanners(next()) }
    function scan(more) {
        step = "scan"
        backend.scanTest(JSON.stringify(Object.assign({ run: next(), test: { id: page, setup: setup } }, more)))
    }
    function open() { if (guarded) { image = true; scan({ image: "" }) } else picker.open() }
    function openFile(path) { image = true; scan({ image: path }) }
    function lying() { result = { state: "unmeasured", text: "Com a folha deitada, uma parte dela fica fora do vidro. Coloque a folha em pé, com o lado curto no lado curto do vidro, e escaneie de novo." }; step = "result" }
    function standing() { step = "scan"; backend.sidewaysTest(JSON.stringify({ run: next(), test: { id: page, setup: setup } })) }

    FileDialog { id: picker; title: "Abrir imagem escaneada"; nameFilters: ["PDF, PNG ou JPEG (*.pdf *.PDF *.png *.PNG *.jpg *.JPG *.jpeg *.JPEG)"]; onAccepted: view.openFile(selectedFile.toString()) }

    Connections {
        target: view.backend
        function onTested(text) {
            const r = JSON.parse(text)
            if (r.run !== view.run) { if (r.key) view.backend.closeFile(r.key); return }
            if (r.key) { view.sheet = r; view.finished = view.backend.finish(JSON.stringify(view.request())) }
            else if (view.step === "start") view.problem = r.text
            else if (r.scanners) {
                view.scanners = r.scanners
                if (r.scanners.length === 1) view.scan({ scanner: r.scanners[0].name }); else view.step = "choose"
            } else if (r.state === "nothing") view.step = "place"
            else if (r.state === "across") view.step = "ask"
            else { view.result = r; view.step = "result" }
        }
        function onStep(text) {
            const s = JSON.parse(text)
            if (s.run === view.printRun && s.step === 3 && view.step === "printing") view.place(false)
        }
        function onTrouble(text) {
            const r = JSON.parse(text)
            if (r.run !== view.printRun) return
            if (view.step === "printing") view.step = "start"
            view.problem = r.cancelled ? "" : r.text || r.notes.map(n => n.title).join("\n")
        }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.fillHeight: true
        color: Theme.desk
        Item {
            id: desk
            anchors { fill: parent; margins: 24 }
            readonly property bool glass: ["place", "choose", "scan", "ask"].indexOf(view.step) >= 0 || (view.step === "result" && view.unread)
            Glass { objectName: "glass"; visible: desk.glass; anchors.fill: parent; scanning: view.step === "scan" && !view.image; far: view.far; crooked: view.state4 === "unmeasured"; calm: view.calm }
            Item {
                id: paper
                objectName: "testPaper"
                readonly property var shown: view.step === "result" && view.result ? view.result.shown || null : null
                readonly property real k: view.setup ? Math.min(desk.width / view.setup.paper.width, (desk.height - 8) / view.setup.paper.height) : 0
                visible: !desk.glass && !!view.sheet
                anchors.centerIn: parent
                width: view.setup ? view.setup.paper.width * k : 0
                height: view.setup ? view.setup.paper.height * k : 0
                Accessible.role: Accessible.Graphic
                Accessible.name: "Folha de teste"
                Rectangle { anchors { fill: parent; topMargin: 6; bottomMargin: -8; leftMargin: 4; rightMargin: -4 } color: "#2814222d" }
                Rectangle { anchors.fill: parent; color: "white" }
                Item {
                    anchors.fill: parent
                    clip: true
                    Item {
                        objectName: "testArt"
                        width: parent.width
                        height: parent.height
                        // As it came out, by the numbers measured.
                        transform: [
                            Scale { origin { x: paper.width / 2; y: paper.height / 2 } xScale: paper.shown ? paper.shown.scale[0] / 100 : 1; yScale: paper.shown ? paper.shown.scale[1] / 100 : 1 },
                            Translate { x: paper.shown ? paper.shown.moved[0] * 72 / 25.4 * paper.k : 0; y: paper.shown ? paper.shown.moved[1] * 72 / 25.4 * paper.k : 0 }
                        ]
                        Image { id: plain; anchors.fill: parent; asynchronous: true; cache: false; source: view.sheet ? "image://pdf/" + view.sheet.key + "/0/p" : ""; sourceSize.width: Math.round(paper.width * Screen.devicePixelRatio) }
                        Image { objectName: "testExact"; anchors.fill: parent; visible: status === Image.Ready; asynchronous: true; cache: false; source: view.sheet && view.finished ? plain.source + "/" + view.finished : ""; sourceSize.width: plain.sourceSize.width }
                    }
                }
                Rectangle { visible: !!paper.shown; anchors { fill: parent; margins: 1 } color: "transparent"; border { width: 3; color: "#a33a00" } }
                Rectangle {
                    visible: !!paper.shown
                    anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 50 }
                    width: Math.min(reach.implicitWidth + 24, parent.width - 20)
                    height: reach.implicitHeight + 14
                    radius: 4
                    color: "#a33a00"
                    Text { id: reach; anchors { fill: parent; margins: 7 } horizontalAlignment: Text.AlignHCenter; wrapMode: Text.Wrap; font { pixelSize: 16; bold: true } color: "#ffffff"; text: "o certo é até a linha" }
                }
            }
        }
    }

    Rectangle {
        objectName: "testSide"
        Layout.preferredWidth: 400
        Layout.fillHeight: true
        color: Theme.bg
        ColumnLayout {
            anchors { fill: parent; margins: 24 }
            spacing: 10
            Flickable {
                id: scroller
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentHeight: words.height
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { }
                ColumnLayout {
                    id: words
                    width: parent.width - 8
                    spacing: 16
                    component Title: Text { Layout.fillWidth: true; wrapMode: Text.Wrap; font { pixelSize: 24; bold: true } color: Theme.ink }
                    component Line: Text { Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 17; color: Theme.ink }
                    component Steps: ColumnLayout {
                        property var list: []
                        Layout.fillWidth: true
                        spacing: 10
                        Repeater {
                            model: parent.list
                            RowLayout {
                                required property string modelData
                                required property int index
                                spacing: 8
                                Text { Layout.preferredWidth: 18; Layout.alignment: Qt.AlignTop; text: index + 1; font { pixelSize: 17; bold: true } color: Theme.ink }
                                Line { text: modelData }
                            }
                        }
                    }
                    component Facts: GridLayout {
                        property var list: []
                        Layout.fillWidth: true
                        columns: 2
                        columnSpacing: 12
                        rowSpacing: 8
                        Repeater {
                            model: parent.list
                            delegate: RowLayout {
                                required property var modelData
                                Layout.columnSpan: 2
                                Layout.fillWidth: true
                                spacing: 12
                                Text { Layout.preferredWidth: 100; Layout.alignment: Qt.AlignTop; text: modelData.label; font.pixelSize: 17; color: Theme.soft }
                                Text { Layout.fillWidth: true; wrapMode: Text.Wrap; text: modelData.value; font { pixelSize: 17; bold: true } color: modelData.good === true ? Theme.good : modelData.good === false ? Theme.bad : Theme.ink }
                            }
                        }
                    }
                    component Warning: Rectangle {
                        property alias text: warning.text
                        visible: text !== ""
                        Layout.fillWidth: true
                        Layout.preferredHeight: warning.implicitHeight + 32
                        radius: 6
                        color: Theme.warn
                        Text { id: warning; anchors { fill: parent; margins: 16 } wrapMode: Text.Wrap; font.pixelSize: 17; color: Theme.ink }
                    }

                    ColumnLayout {
                        visible: view.step === "start" || view.step === "printing"
                        Layout.fillWidth: true
                        spacing: 16
                        Title { text: "Testar esta impressora" }
                        Line { text: "Vou imprimir uma folha de teste. Depois você põe a folha no scanner, e eu confiro se o papel sai igual à prévia." }
                        Facts { list: [{ label: "Impressora", value: view.printerText }, { label: "Papel", value: view.paperText }].concat(view.qualityText ? [{ label: "Qualidade", value: view.qualityText }] : []) }
                        Line { text: "Ponha 1 folha deste papel na impressora. O teste vale só para estes ajustes." }
                        Warning { text: view.problem }
                    }
                    ColumnLayout {
                        visible: view.step === "place"
                        Layout.fillWidth: true
                        spacing: 16
                        Title { text: view.far ? "Ponha a mesma folha de novo" : "Ponha a folha no scanner" }
                        Warning { text: view.problem }
                        Steps {
                            list: (view.far || view.page !== (view.sheet ? view.sheet.id : -1) ? [] : ["Espere a folha de teste sair da impressora."]).concat([
                                "Abra a tampa do scanner.",
                                "Ponha a folha com o lado impresso para baixo e o lado curto no lado curto do vidro. Deixe uma folga de uns 3 mm do canto " + (view.far ? "oposto ao marcado." : "marcado."),
                                "Feche a tampa sem mexer na folha."])
                        }
                    }
                    ColumnLayout {
                        visible: view.step === "choose"
                        Layout.fillWidth: true
                        spacing: 10
                        Title { text: "Em qual scanner está a folha?" }
                        Repeater {
                            model: view.scanners
                            Btn { required property var modelData; Layout.fillWidth: true; implicitHeight: 48; kind: "line"; text: modelData.label; onClicked: view.scan({ scanner: modelData.name }) }
                        }
                    }
                    ColumnLayout {
                        visible: view.step === "scan"
                        Layout.fillWidth: true
                        spacing: 16
                        Title { text: view.image ? "Medindo a imagem…" : view.scanners.length ? "Escaneando…" : "Procurando o scanner…" }
                        Line { text: view.image ? "Leva alguns segundos." : view.scanners.length ? "Confirme na janela que se abriu e não levante a tampa. Pode levar um minuto." : "Pode levar um minuto." }
                    }
                    ColumnLayout {
                        visible: view.step === "ask"
                        Layout.fillWidth: true
                        spacing: 16
                        Title { text: "A folha está em pé ou deitada no vidro?" }
                        Line { text: "O desenho apareceu deitado. Só pela imagem não dá para saber se foi a folha ou se a impressora girou a página." }
                        Line { text: "Em pé quer dizer com o lado curto da folha no lado curto do vidro."; color: Theme.soft }
                    }
                    ColumnLayout {
                        visible: view.step === "result"
                        Layout.fillWidth: true
                        spacing: 16
                        Title { text: view.result && view.result.title ? view.result.title : view.state4 === "failed" && !view.image ? "Não consegui escanear" : "Não consegui medir" }
                        Warning { text: view.state4 === "wrong" ? view.result.text : "" }
                        Facts { visible: list.length > 0; list: view.result && view.result.rows ? view.result.rows : [] }
                        Line { visible: view.state4 !== "wrong"; text: view.result ? view.result.text : "" }
                        Line { visible: view.state4 === "unmeasured"; text: "Isso não quer dizer que a impressora esteja errada." }
                        Steps { visible: view.state4 === "unmeasured"; list: ["Endireite a folha e deixe ela dentro do vidro.", "Confira se o lado impresso está para baixo.", "Limpe o vidro, se tiver pó ou manchas."] }
                        Line { visible: view.state4 === "verified" || view.state4 === "position"; color: Theme.soft; text: "Vale para " + (view.setup ? view.setup.about : "") + ". Se a impressora ou os ajustes mudarem, eu aviso para testar de novo." }
                    }
                }
            }
            component Big: Btn { Layout.fillWidth: true; implicitHeight: 60; font.pixelSize: 18; kind: "main" }
            component Small: Btn { Layout.fillWidth: true; implicitHeight: 48; kind: "line" }
            Big { visible: view.step === "start"; enabled: !!view.sheet; symbol: "print"; text: "Imprimir folha de teste"; onClicked: view.send() }
            Small { visible: view.step === "start" && !!view.sheet && view.sheet.waiting !== null; text: "Já tenho a folha deste teste"; onClicked: { view.page = view.sheet.waiting; view.place(false) } }
            Text { visible: view.step === "printing"; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 17; color: Theme.soft; text: "Conferindo a folha e mandando para a impressora…" }
            Big { visible: view.step === "place"; text: "Já coloquei"; onClicked: view.find() }
            Big { visible: view.step === "ask"; text: "Em pé"; onClicked: view.standing() }
            Big { visible: view.step === "ask"; text: "Deitada"; onClicked: view.lying() }
            Big { visible: view.step === "result" && (view.state4 === "incomplete" || view.unread); text: "Escanear de novo"; onClicked: view.place(false) }
            Small { visible: view.step === "place" || (view.step === "result" && view.unread); text: "Abrir uma imagem escaneada"; onClicked: view.open() }
            Big { visible: view.step === "result" && view.state4 === "wrong"; text: "Testar de novo"; onClicked: view.start() }
            Big { visible: view.step === "result" && (view.state4 === "verified" || view.state4 === "position"); text: "Voltar para Imprimir"; onClicked: view.leave() }
            Small { visible: view.step === "result" && view.state4 === "position"; text: "Escanear de novo a mesma folha"; onClicked: view.place(true) }
            Small { visible: view.step === "result" && view.state4 === "verified"; text: "Testar de novo"; onClicked: view.start() }
            Small { visible: (view.step === "result" && view.unread) || (view.step === "place" && view.problem !== ""); text: "Imprimir outra folha de teste"; onClicked: view.start() }
            Small { visible: view.step === "scan" || view.step === "choose"; text: "Cancelar"; onClicked: { view.stop(); view.place(view.far) } }
            Small { visible: view.step === "printing"; text: "Cancelar"; onClicked: view.stop() }
            Small { visible: ["scan", "choose", "printing"].indexOf(view.step) < 0 && !(view.step === "result" && (view.state4 === "verified" || view.state4 === "position")); symbol: "back"; text: "Voltar para Imprimir"; onClicked: view.leave() }
        }
    }
}
