import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

RowLayout {
    id: view
    required property var backend
    required property var doc
    property var printers: []
    property int page: 0
    property string range: "all"
    property string typed: ""
    property int copies: 1
    property int turn: 0
    property bool grey: false
    property bool more: false
    // "" until the user answers; only asked when 100% would lose something.
    property string size: ""
    property var picks: ({})
    property int queueIndex: 0
    property string paperKey: ""
    property var sheet: null
    property string error: ""
    property int at: 0
    property int stage: -1
    property int job: 0
    property string problem: ""
    signal back
    signal showQueue

    readonly property var groups: {
        const out = []
        for (let i = 0; i < printers.length; i++) {
            const p = printers[i], g = out.find(o => o.device === p.device)
            if (g) g.members.push(i); else out.push({ device: p.device, label: p.model || p.info, info: p.info, members: [i] })
        }
        for (const g of out) if (g.members.length === 1) g.label = g.info
        return out
    }
    readonly property var printer: printers[queueIndex] || null
    readonly property var group: groups.find(g => g.members.indexOf(queueIndex) >= 0) || null
    readonly property var paper: printer && printer.papers ? printer.papers.find(p => p.key === paperKey) || printer.papers[0] : null
    readonly property var color: printer && printer.options ? printer.options.ColorModel : null
    readonly property bool canGrey: !!color && color.choices.length > 1 && color.choices.some(c => c[0] === "Gray")
    readonly property bool onlyGrey: !color || color.choices.every(c => c[0] === "Gray")
    readonly property string wanted: range === "all" ? "" : range === "one" ? String(page + 1) : typed
    readonly property bool missing: range === "some" && typed.trim() === ""
    readonly property var cutPages: sheet ? sheet.pages.filter(p => p.cut || p.tooBig).map(p => p.page) : []
    property bool losing: false
    property bool tooBig: false
    readonly property bool ready: !!sheet && !missing && error === "" && (!losing || size !== "")
    readonly property bool sending: stage >= 0
    readonly property bool checking: stage >= 0 && stage < 3 && problem === ""
    readonly property int impressions: {
        if (!sheet) return 0
        const two = printer && (picks.Duplex || "None") !== "None"
        return (two ? Math.ceil(sheet.pages.length / 2) : sheet.pages.length) * copies
    }
    readonly property var translated: ({ Stationery: "Papel comum", PhotographicHighGloss: "Foto alto brilho", Photographic: "Foto", PhotographicSemiGloss: "Foto semibrilho", PhotographicGlossy: "Foto brilhante", PhotographicMatte: "Foto fosca", StationeryLetterhead: "Timbrado", Envelope: "Envelope", StationeryCoated: "Papel revestido", Draft: "Rascunho", Normal: "Normal", High: "Alta", None: "Só frente", DuplexNoTumble: "Vira pela borda longa", DuplexTumble: "Vira pela borda curta", Auto: "Automática", Main: "Principal", "com.brotherRecycled": "Reciclado" })
    property int version: 0
    spacing: 0

    function start(d, current) {
        doc = d; page = current; range = d.sizes.length > 1 ? "all" : "all"; typed = ""; copies = 1; turn = 0; size = ""; at = 0; stage = -1; problem = ""
        rebuild(true)
    }
    function setPrinters(list) {
        printers = list
        let i = list.findIndex(p => p.default && p.papers)
        if (i < 0) i = list.findIndex(p => p.papers)
        chooseQueue(Math.max(0, i))
    }
    function chooseQueue(i) {
        queueIndex = i
        const p = printers[i]
        const next = {}
        if (p && p.options) for (const k in p.options) next[k] = p.options[k].default
        picks = next
        paperKey = p && p.paper ? p.paper : ""
        grey = !!(p && p.options && p.options.ColorModel && p.options.ColorModel.default === "Gray")
        rebuild(true)
    }
    function setPick(k, v) { const next = Object.assign({}, picks); next[k] = v; picks = next }
    function dropSheet() { if (sheet) backend.closeFile(sheet.key); sheet = null }
    function rebuild(fresh) {
        if (!visible || !doc) return
        if (fresh) { size = ""; losing = false }
        error = ""
        if (missing || !paper) { version++; dropSheet(); return }
        version++
        wait.restart()
    }
    function send() {
        problem = ""; stage = 0; job = 0
        const options = []
        for (const k in picks) options.push([k, k === "ColorModel" && canGrey ? (grey ? "Gray" : picks[k] === "Gray" ? color.choices.find(c => c[0] !== "Gray")[0] : picks[k]) : picks[k]])
        backend.print(JSON.stringify({ sheet: sheet.key, title: doc.title, queue: printer.name, ppd: printer.ppd, paper: paper.key, copies: copies, options: options }))
    }
    function shortName(p) { const t = p.info.split(" - ").pop().replace(/^papel /i, "").replace(/ \d+ ?g$/, ""); return t.charAt(0).toUpperCase() + t.slice(1) }
    function paperName(key) { const [a, b] = key.split("."); return ({ Letter: "Carta", Oficio: "Ofício", Legal: "Legal" }[a] || a) + (b === "Borderless" ? " sem borda" : "") }
    function percents() { const v = sheet.pages.map(p => Math.round(p.scale * 100)); const a = Math.min(...v), b = Math.max(...v); return a === b ? a + "%" : a + "% a " + b + "%" }
    function fitPercents() { const v = sheet ? sheet.pages.map(p => Math.floor(p.fit * 100)) : [100]; return Math.min(...v) + "%" }

    onWantedChanged: { at = 0; rebuild(true) }
    onTurnChanged: rebuild(true)
    onPaperKeyChanged: rebuild(true)
    onVisibleChanged: if (!visible) { version++; dropSheet() }

    Timer {
        id: wait
        interval: 120
        onTriggered: view.backend.buildSheet(JSON.stringify({ version: view.version, doc: view.doc.key, pages: view.wanted, paper: view.paper, fit: view.size === "fit", turn: view.turn }))
    }
    Connections {
        target: view.backend
        function onSheetReady(text) {
            const r = JSON.parse(text)
            if (r.version !== view.version) { if (r.key) view.backend.closeFile(r.key); return }
            view.dropSheet()
            if (r.error) { view.error = r.error; return }
            view.sheet = r
            view.at = Math.min(view.at, r.pages.length - 1)
            if (view.size !== "fit") { view.losing = view.cutPages.length > 0; view.tooBig = r.pages.some(p => p.tooBig) }
        }
        function onStep(text) { const s = JSON.parse(text); view.stage = s.step; if (s.job) view.job = s.job }
        function onTrouble(text) { view.problem = text }
    }

    Rectangle {
        Layout.preferredWidth: 148
        Layout.fillHeight: true
        color: "#eef1f4"
        PageStrip {
            anchors.fill: parent
            doc: view.doc
            enabled: !view.sending
            chosen: view.sheet ? view.sheet.pages.map(p => p.page - 1) : []
            current: view.sheet && view.sheet.pages[view.at] ? view.sheet.pages[view.at].page - 1 : view.page
            onPicked: i => {
                const n = view.sheet ? view.sheet.pages.findIndex(p => p.page === i + 1) : -1
                if (n >= 0 && view.range !== "one") view.at = n
                else { view.page = i; view.range = "one" }
            }
        }
        Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: "#b4c0c9" }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.fillHeight: true
        color: "#c9d2d9"
        ColumnLayout {
            anchors { fill: parent; margins: 24 }
            spacing: 14
            Item {
                id: desk
                Layout.fillWidth: true
                Layout.fillHeight: true
                readonly property var info: view.sheet ? view.sheet.pages[Math.min(view.at, view.sheet.pages.length - 1)] : null
                readonly property bool turned: !!info && info.rotated
                readonly property real pw: view.paper ? (turned ? view.paper.height : view.paper.width) : 1
                readonly property real ph: view.paper ? (turned ? view.paper.width : view.paper.height) : 1
                readonly property real k: Math.min(width / pw, height / ph)
                WheelHandler {
                    property real sum: 0
                    onWheel: e => {
                        sum += e.angleDelta.y
                        if (Math.abs(sum) < 100 || !view.sheet) return
                        view.at = Math.max(0, Math.min(view.sheet.pages.length - 1, view.at + (sum < 0 ? 1 : -1)))
                        sum = 0
                    }
                }
                Rectangle {
                    anchors { fill: paper; topMargin: 6; bottomMargin: -8; leftMargin: 4; rightMargin: -4 }
                    color: "#2814222d"
                    visible: paper.visible
                }
                Rectangle {
                    id: paper
                    visible: !!desk.info
                    anchors.centerIn: parent
                    width: desk.pw * desk.k
                    height: desk.ph * desk.k
                    Image {
                        anchors.fill: parent
                        asynchronous: true
                        cache: false
                        retainWhileLoading: true
                        source: view.sheet ? "image://pdf/" + view.sheet.key + "/" + view.at + "/p" + (desk.turned ? "t" : "") + (view.grey || view.onlyGrey ? "g" : "") : ""
                        sourceSize.width: Math.round(paper.width * Screen.devicePixelRatio)
                    }
                    Rectangle {
                        readonly property real m: view.paper ? view.paper.left * desk.k : 0
                        visible: !!desk.info && (desk.info.cut || desk.info.tooBig)
                        anchors.fill: parent
                        color: "transparent"
                        border { width: Math.max(3, m); color: "#d9ffffff" }
                        Rectangle { anchors { fill: parent; margins: parent.m } color: "transparent"; border { width: 2; color: "#a33a00" } }
                    }
                }
                Text {
                    anchors.centerIn: parent
                    width: Math.min(420, parent.width)
                    visible: !desk.info
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    font.pixelSize: 18
                    color: "#14222d"
                    text: view.error !== "" ? view.error : view.missing ? "Escreva quais páginas quer, como 1-3, 5." : view.paper ? "Montando a folha…" : ""
                }
            }
            RowLayout {
                visible: !!view.sheet && view.sheet.pages.length > 1
                Layout.alignment: Qt.AlignHCenter
                spacing: 12
                Btn { kind: "line"; text: "‹"; Accessible.name: "Folha anterior"; enabled: view.at > 0; onClicked: view.at-- }
                Text { text: view.sheet ? "Folha " + (view.at + 1) + " de " + view.sheet.pages.length + (desk.info && desk.info.page !== view.at + 1 ? " (página " + desk.info.page + ")" : "") : ""; font { pixelSize: 17; bold: true } color: "#14222d" }
                Btn { kind: "line"; text: "›"; Accessible.name: "Próxima folha"; enabled: !!view.sheet && view.at < view.sheet.pages.length - 1; onClicked: view.at++ }
            }
            Text {
                Layout.alignment: Qt.AlignHCenter
                font { pixelSize: 18; bold: true }
                color: "#14222d"
                text: view.sheet && desk.info ? view.paperName(view.paper.key) + (desk.turned ? " deitada, " : " em pé, ") + view.percents() + " do tamanho, " + (view.grey || view.onlyGrey ? "em preto e branco" : "colorida") : " "
            }
        }
    }

    Rectangle {
        Layout.preferredWidth: 400
        Layout.fillHeight: true
        color: "#ffffff"

        ColumnLayout {
            anchors { fill: parent; margins: 24 }
            visible: !view.sending
            spacing: 14
            Flickable {
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentHeight: options.height
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar { }
                ColumnLayout {
                    id: options
                    width: parent.width - 8
                    spacing: 16
                    component Head: Text { font { pixelSize: 16; bold: true } color: "#14222d" }

                    ColumnLayout {
                        visible: !!view.group && view.group.members.length > 1
                        Layout.fillWidth: true
                        spacing: 8
                        Head { text: "Papel na " + (view.group ? view.group.label : "") }
                        GridLayout {
                            columns: 3
                            columnSpacing: 8
                            rowSpacing: 8
                            Repeater {
                                model: view.group ? view.group.members : []
                                Btn {
                                    required property int modelData
                                    Layout.fillWidth: true
                                    Layout.preferredWidth: 100
                                    leftPadding: 4
                                    rightPadding: 4
                                    kind: "line"
                                    on: modelData === view.queueIndex
                                    text: view.shortName(view.printers[modelData])
                                    onClicked: view.chooseQueue(modelData)
                                }
                            }
                        }
                    }
                    ColumnLayout {
                        visible: view.groups.length > 1 || (!!view.group && view.group.members.length === 1)
                        Layout.fillWidth: true
                        spacing: 8
                        Head { text: "Impressora" }
                        Pick {
                            Layout.fillWidth: true
                            model: view.groups.map(g => ({ key: g.members[0], label: g.label }))
                            currentIndex: view.groups.indexOf(view.group)
                            onActivated: i => view.chooseQueue(view.groups[i].members.find(m => view.printers[m].default) ?? view.groups[i].members[0])
                        }
                        Text { visible: !!view.printer && !!view.printer.error; text: view.printer ? view.printer.error || "" : ""; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: "#8f3200" }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 8
                        Head { text: "Páginas" }
                        RowLayout {
                            spacing: 8
                            Repeater {
                                model: [["all", "Todas"], ["one", "Esta página"], ["some", "Escolher"]]
                                Btn {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    Layout.preferredWidth: 100
                                    leftPadding: 4
                                    rightPadding: 4
                                    kind: "line"
                                    on: view.range === modelData[0]
                                    text: modelData[1]
                                    onClicked: {
                                        if (modelData[0] === "one" && view.sheet && view.range !== "one") view.page = view.sheet.pages[view.at].page - 1
                                        view.range = modelData[0]
                                        if (modelData[0] === "some") field.forceActiveFocus()
                                    }
                                }
                            }
                        }
                        TextField {
                            id: field
                            visible: view.range === "some"
                            Layout.fillWidth: true
                            implicitHeight: 44
                            font.pixelSize: 16
                            color: "#14222d"
                            placeholderText: "1-3, 5"
                            placeholderTextColor: "#5b6a76"
                            text: view.typed
                            onTextEdited: view.typed = text
                            background: Rectangle { radius: 6; border { width: 2; color: view.error !== "" ? "#a33a00" : field.activeFocus ? "#0b5394" : "#9aa8b3" } }
                        }
                    }
                    RowLayout {
                        spacing: 24
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.preferredWidth: 100
                            spacing: 8
                            Head { text: "Cópias" }
                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: 46
                                radius: 6
                                border { width: 2; color: "#9aa8b3" }
                                RowLayout {
                                    anchors { fill: parent; margins: 2 }
                                    spacing: 0
                                    Btn { text: "−"; implicitHeight: 42; Accessible.name: "Menos uma cópia"; enabled: view.copies > 1; onClicked: view.copies-- }
                                    TextInput {
                                        Layout.fillWidth: true
                                        horizontalAlignment: Text.AlignHCenter
                                        font { pixelSize: 18; bold: true }
                                        color: "#14222d"
                                        text: view.copies
                                        validator: IntValidator { bottom: 1; top: 99 }
                                        selectByMouse: true
                                        onTextEdited: if (acceptableInput) view.copies = Number(text)
                                        onEditingFinished: text = Qt.binding(() => view.copies)
                                        Accessible.name: "Cópias"
                                    }
                                    Btn { text: "+"; implicitHeight: 42; Accessible.name: "Mais uma cópia"; enabled: view.copies < 99; onClicked: view.copies++ }
                                }
                            }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.preferredWidth: 100
                            spacing: 8
                            Head { text: "Cor" }
                            Btn { Layout.fillWidth: true; implicitHeight: 46; kind: "line"; enabled: view.canGrey; text: view.grey || view.onlyGrey ? "Preto e branco" : "Colorido"; onClicked: view.grey = !view.grey }
                        }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 8
                        Head { Layout.fillWidth: true; wrapMode: Text.Wrap; text: !view.losing ? "Tamanho" : view.tooBig ? "A página é maior que a folha" : "A arte vai até a beirada da folha" }
                        Text {
                            visible: view.losing
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            font.pixelSize: 16
                            color: "#41525f"
                            text: view.tooBig ? "Em 100% ela sai cortada." : view.paper ? "A impressora não alcança os últimos " + Math.round(Math.max(view.paper.left, view.paper.top) / 72 * 25.4) + " mm." : ""
                        }
                        Repeater {
                            model: view.losing ? [["fit", "Encolher para " + view.fitPercents(), "Aparece inteira, com borda branca"], ["actual", "Manter 100%", view.tooBig ? "Perde o que passa da folha" : "Perde a beirada"]]
                                               : [["actual", "Tamanho real, 100%", "Sem nenhum ajuste"], ["fit", "Ajustar à folha", "Aumenta ou encolhe até caber"]]
                            Rectangle {
                                id: card
                                required property var modelData
                                readonly property bool on: view.size === modelData[0] || (!view.losing && view.size === "" && modelData[0] === "actual")
                                Layout.fillWidth: true
                                Layout.preferredHeight: 62
                                radius: 6
                                color: on ? "#e3eff9" : cardArea.containsMouse ? "#eaeff3" : "#ffffff"
                                border { width: activeFocus ? 3 : 2; color: activeFocus ? "#f0a500" : on ? "#0b5394" : "#9aa8b3" }
                                activeFocusOnTab: true
                                function choose() { if (view.size === modelData[0]) return; const was = view.size === "fit"; view.size = modelData[0]; if (was || view.size === "fit") view.rebuild(false) }
                                Keys.onSpacePressed: choose()
                                Accessible.role: Accessible.RadioButton
                                Accessible.name: modelData[1]
                                Column {
                                    anchors { left: parent.left; leftMargin: 14; verticalCenter: parent.verticalCenter }
                                    Text { text: card.modelData[1]; font { pixelSize: 16; bold: true } color: "#14222d" }
                                    Text { text: card.modelData[2]; font.pixelSize: 15; color: "#41525f" }
                                }
                                MouseArea { id: cardArea; anchors.fill: parent; hoverEnabled: true; onClicked: card.choose() }
                            }
                        }
                    }
                    RowLayout {
                        spacing: 4
                        Btn { kind: "link"; leftPadding: 0; text: view.turn ? "Desvirar" : "Virar de cabeça para baixo"; onClicked: view.turn = view.turn ? 0 : 180 }
                        Item { Layout.fillWidth: true }
                        Btn { kind: "link"; rightPadding: 0; text: view.more ? "Menos opções" : "Mais opções"; onClicked: view.more = !view.more }
                    }
                    GridLayout {
                        visible: view.more && !!view.printer && !!view.printer.options
                        columns: 2
                        columnSpacing: 12
                        rowSpacing: 8
                        Text { text: "Folha"; font.pixelSize: 16; color: "#14222d" }
                        Pick {
                            Layout.fillWidth: true
                            model: view.printer && view.printer.papers ? view.printer.papers.map(p => ({ key: p.key, label: view.paperName(p.key) })) : []
                            currentIndex: view.printer && view.printer.papers ? view.printer.papers.findIndex(p => p.key === view.paperKey) : -1
                            onActivated: view.paperKey = currentValue
                        }
                        Repeater {
                            model: view.printer && view.printer.options ? [["MediaType", "Tipo de papel"], ["Duplex", "Dois lados"], ["cupsPrintQuality", "Qualidade"], ["InputSlot", "Bandeja"]].filter(o => view.printer.options[o[0]] && view.printer.options[o[0]].choices.length > 1) : []
                            RowLayout {
                                id: extra
                                required property var modelData
                                readonly property var choices: view.printer && view.printer.options && view.printer.options[modelData[0]] ? view.printer.options[modelData[0]].choices : []
                                Layout.columnSpan: 2
                                Layout.fillWidth: true
                                spacing: 12
                                Text { Layout.preferredWidth: 100; text: extra.modelData[1]; font.pixelSize: 16; color: "#14222d" }
                                Pick {
                                    Layout.fillWidth: true
                                    model: extra.choices.map(c => ({ key: c[0], label: view.translated[c[0]] || c[1] }))
                                    currentIndex: extra.choices.findIndex(c => c[0] === view.picks[extra.modelData[0]])
                                    onActivated: view.setPick(extra.modelData[0], currentValue)
                                }
                            }
                        }
                    }
                }
            }
            Text {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                font.pixelSize: 16
                color: "#41525f"
                text: view.printers.length === 0 ? "Nenhuma impressora instalada neste computador." : view.missing || view.error !== "" ? "Falta escolher as páginas." : view.losing && view.size === "" ? "Falta escolher o tamanho." : ""
                visible: text !== ""
            }
            Btn {
                objectName: "printButton"
                Layout.fillWidth: true
                implicitHeight: 60
                font.pixelSize: 20
                kind: "main"
                enabled: view.ready
                text: "Imprimir " + (view.impressions === 1 || view.impressions === 0 ? "1 folha" : view.impressions + " folhas")
                onClicked: view.send()
            }
        }

        ColumnLayout {
            anchors { fill: parent; margins: 24 }
            visible: view.sending
            spacing: 18
            Text { text: view.problem !== "" ? "Impressão parada" : view.stage === 4 ? "Impressão terminada" : "Imprimindo"; font { pixelSize: 22; bold: true } color: "#14222d" }
            Repeater {
                model: ["Impressora ligada e sem aviso de erro", "Folha igual à tela", "Ajustes conferidos na fila", "Impressora terminou"]
                RowLayout {
                    required property string modelData
                    required property int index
                    readonly property bool done: view.stage > index
                    readonly property bool now: view.stage === index
                    spacing: 12
                    Text { Layout.preferredWidth: 64; text: done ? "Certo" : now ? (view.problem !== "" ? "Parou" : "Agora") : "Falta"; font { pixelSize: 16; bold: true } color: done ? "#17663a" : now ? (view.problem !== "" ? "#8f3200" : "#0b5394") : "#4a5a66" }
                    Text { text: modelData; font.pixelSize: 16; color: "#14222d" }
                }
            }
            Rectangle {
                visible: view.problem !== ""
                Layout.fillWidth: true
                Layout.preferredHeight: why.implicitHeight + 32
                radius: 6
                color: "#fff0d4"
                Text { id: why; anchors { fill: parent; margins: 16 } wrapMode: Text.Wrap; font.pixelSize: 17; color: "#14222d"; text: view.problem + (view.stage < 3 ? "\nNada foi impresso." : "") }
            }
            Text { visible: view.stage === 3 && view.problem === ""; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: "#41525f"; text: "Pode voltar ao PDF. A impressão continua e aparece na fila." }
            Item { Layout.fillHeight: true }
            Btn { visible: view.problem !== "" && view.stage < 3; Layout.fillWidth: true; implicitHeight: 60; font.pixelSize: 20; kind: "main"; text: "Conferir de novo"; onClicked: view.send() }
            Btn { visible: view.stage === 3 && view.problem === ""; Layout.fillWidth: true; kind: "danger"; implicitHeight: 48; text: "Cancelar impressão"; onClicked: view.backend.jobAction(view.job, "cancel") }
            Btn { visible: view.stage >= 3; Layout.fillWidth: true; kind: "line"; implicitHeight: 48; text: "Ver a fila"; onClicked: view.showQueue() }
            Btn { visible: view.problem !== "" || view.stage === 4; Layout.fillWidth: true; kind: "line"; implicitHeight: 48; text: "Mudar os ajustes"; onClicked: { view.stage = -1; view.problem = "" } }
        }
    }
}
