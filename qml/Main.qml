import QtCore
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import QtQuick.Layouts
import piduf

ApplicationWindow {
    id: win
    property var docs: []
    property int tab: -1
    property bool printing: false
    property bool testing: false
    readonly property bool checking: printView.checking || testView.checking
    property bool queueOpen: false
    property var asking: null
    property bool still: false
    readonly property bool tight: width < 1120
    // The print screen keeps its settings in sight: in a narrow window the list of prints covers the sheet instead.
    readonly property bool listOver: printing && width < 1380
    // The system asks for less motion.
    property bool calm: false
    property bool guarded: false
    readonly property var doc: docs[tab] || null
    readonly property var reader: doc && views.count > tab ? views.itemAt(tab) : null
    readonly property alias preview: printView
    readonly property alias trial: testView
    readonly property alias chooser: picker
    readonly property var queue: parse(engine.queueJson, { active: [], done: [] })
    width: 1280
    height: 860
    minimumWidth: 1020
    minimumHeight: 690
    visible: true
    color: Theme.bg
    title: doc ? doc.title : ""
    palette { window: Theme.bg; windowText: Theme.ink; base: Theme.bg; text: Theme.ink; button: Theme.bg; buttonText: Theme.ink; highlight: Theme.main; highlightedText: "white" }

    function parse(text, fallback) { try { return text ? JSON.parse(text) : fallback } catch (e) { return fallback } }
    function open(path, password) {
        const known = docs.findIndex(d => d.path === path)
        if (known >= 0) { tab = known; return }
        const r = JSON.parse(engine.openFile(path, password || ""))
        if (r.password) { asking = { path: path, title: r.title, wrong: !!password }; secret.text = ""; ask.open(); return }
        if (r.error) { toast("Não consegui abrir " + r.title + ": " + r.error); return }
        if (r.unsized) toast(r.unsized + ". Mostrando como Carta.")
        docs = docs.concat([r])
        tab = docs.length - 1
    }
    function openMany(text) { if (checking) return; const list = parse(text, []); if (list.length) leavePrint(); for (const p of list) open(p); raise(); requestActivate() }
    function pick() { if (guarded) engine.pickFiles(); else picker.open() }
    function closeTab(i) {
        if (checking) return
        leavePrint()
        const gone = docs[i]
        docs = docs.filter((_, n) => n !== i)
        if (tab >= docs.length || i < tab) tab--
        if (tab < 0 && docs.length) tab = 0
        engine.closeFile(gone.key)
    }
    function read(i) { if (checking) return; leavePrint(); tab = i }
    function leavePrint() { if (checking) return; if (testing) testView.leave(); printing = false }
    function goTest() {
        const p = printView
        testView.setup = p.setup
        testView.printerText = p.group ? p.group.label : p.printer.info
        testView.paperText = p.paperText
        testView.qualityText = p.qualityText
        testing = true
        testView.start()
    }
    function goPrint() {
        if (!doc || printing) return
        const page = reader ? reader.current : 0
        printing = true
        printView.start(doc, page)
        engine.loadPrinters()
    }
    function toast(text) { message.text = text; bubble.visible = true; hide.restart() }
    Timer { id: moreShot; interval: 900; onTriggered: { printView.more = false; printView.toggleMore() } }
    Timer { id: settle; interval: 900; onTriggered: { printView.size = "fit"; printView.rebuild(false); printView.grey = true } }
    Timer { id: turnShot; interval: 900; onTriggered: printView.rotate() }
    Timer {
        id: testShot
        property string view
        interval: 500
        onTriggered: {
            const states = ["never", "verified", "position", "changed", "wrong"].filter(s => view.indexOf("test-line-" + s) === 0)
            if (states.length) { printView.tested = { state: states[0], pdf: false }; return }
            goTest()
            const good = (s, title, text, place) => ({ state: s, title: title, text: text, shown: null, rows: [{ label: "Tamanho", value: "100%", good: true }, place, { label: "Beiradas", value: "Só falta a margem da impressora, 3 mm", good: true }] })
            const show = r => { testView.result = r; testView.step = "result" }
            const part = view.split("-")[1]
            if (part === "place") testView.place(false)
            if (part === "again") testView.place(true)
            if (part === "stopped") testView.problem = "A impressora está sem papel."
            if (part === "scan") { testView.scanners = [{}]; testView.step = "scan" }
            if (part === "choose") { testView.scanners = [{ name: "a", label: "Epson L4260" }, { name: "b", label: "Canon LiDE 400" }]; testView.step = "choose" }
            if (part === "ask") testView.step = "ask"
            if (part === "ok") show(good("verified", "Conferida", "O papel saiu como na prévia. Aceito até 1% de diferença no tamanho e 1,5 mm na posição. A medida pode errar 0,5% no tamanho e 0,5 mm na posição.", { label: "Posição", value: "Certa", good: true }))
            if (part === "position") show(good("position", "Conferida, menos a posição", "O tamanho e as beiradas estão certos. Para medir a posição, as beiradas do papel precisam aparecer dos quatro lados. Se quiser, escaneie de novo a mesma folha, com a folga do outro lado. A medida pode errar 0,5% no tamanho.", { label: "Posição", value: "Não deu para medir", good: null }))
            if (part === "wrong") show({ state: "wrong", title: "Saiu errada", text: "A página saiu menor: 97% do tamanho.\n10 cm na tela saem com cerca de 9,7 cm no papel.\nO que você imprimir com estes ajustes pode sair do mesmo jeito. A medida pode errar 0,5% no tamanho e 0,5 mm na posição.", shown: { scale: [97, 97], moved: [0, 0] }, rows: [{ label: "Tamanho", value: "97%", good: false }, { label: "Posição", value: "Certa", good: true }, { label: "Beiradas", value: "Só falta a margem da impressora, 3 mm", good: true }] })
            if (part === "lost") show({ state: "unmeasured", text: "Achei as marcas, mas não consegui ler o código da folha. Limpe o vidro e escaneie de novo." })
            if (part === "none") show({ state: "failed", text: "Não achei nenhum scanner. Veja se está ligado e conectado. Se ele usa a rede, o firewall deste computador pode ter bloqueado: libere o programa scanimage para o endereço do scanner. Você também pode escanear por outro programa e abrir a imagem aqui." })
        }
    }
    function demo(view) {
        const m = 8.5, a4 = { key: "A4", width: 595.28, height: 841.89, left: m, right: m, top: m, bottom: m }
        const make = (n, info, media, def) => ({ name: n, info: info, model: "Epson L4260", device: "x", "default": def, ppd: "", paper: "A4", papers: [a4], options: { MediaType: { "default": media, choices: [["Stationery", ""], ["PhotographicHighGloss", ""]] }, ColorModel: { "default": "RGB", choices: [["Gray", ""], ["RGB", ""]] }, Duplex: { "default": "None", choices: [["None", ""], ["DuplexNoTumble", ""]] } } })
        if (view.indexOf("print") === 0) {
            printing = true
            printView.start(doc, 0)
            printView.setPrinters([make("a", "Epson - papel brilhante", "PhotographicHighGloss", true), make("b", "Epson - papel comum", "Stationery", false), make("c", "Epson - papel diplomata 180g", "Stationery", false)])
            if (view === "print-range") printView.tick(1)
            if (view === "print-fit") settle.start()
            if (view === "print-more") { printView.more = true; moreShot.start() }
            if (view === "print-turn") turnShot.start()
            if (view === "print-check") { printView.stage = 1; printView.progress = { pass: "original", page: 12, of: 300 } }
            if (view === "print-differs") { printView.stage = 1; printView.problem = "A página 1 sairia diferente do PDF original na área marcada."; printView.mark = { at: 0, area: [0.32, 0.36, 0.4, 0.2] } }
            if (view === "print-stop") { printView.stage = 0; printView.problem = "A impressora está sem papel." }
        }
        if (view.indexOf("test") === 0) {
            printing = true
            printView.start(doc, 0)
            const quality = { cupsPrintQuality: { "default": "High", choices: [["Normal", ""], ["High", ""]] } }
            const list = [make("a", "Epson - papel brilhante", "PhotographicHighGloss", true), make("b", "Epson - papel comum", "Stationery", false)]
            for (const p of list) Object.assign(p.options, quality)
            printView.setPrinters(list)
            testShot.view = view
            testShot.start()
        }
        still = true
        if (view.indexOf("dark") >= 0) Theme.mode = "dark"
        if (view === "none") { printing = true; printView.start(doc, 0); printView.setPrinters([]) }
        if (view === "read-dark") menuButton.clicked()
        if (view.indexOf("narrow") >= 0) width = minimumWidth
        if (view === "queue" || view.indexOf("narrow") >= 0) { queueOpen = true; engine.queueJson = JSON.stringify({ active: [{ id: 1, title: "convite.pdf", state: "processing", printer: "Epson - papel brilhante", mine: true, copies: "1", sheets: 1, sheet: false }, { id: 2, title: "cartões.pdf", state: "pending-held", printer: "Epson - papel comum", mine: true, copies: "2", sheets: 2, sheet: false }], done: [{ id: 0, title: "etiquetas.pdf", state: "completed" }] }) }
        if (view === "find") { box.text = "a"; engine.search(doc.key, "a") }
    }

    Component.onCompleted: { guarded = engine.listen(); if (!guarded) openMany(engine.arguments()); engine.refreshQueue() }
    onClosing: e => { if (win.checking) { e.accepted = false; toast("Espere a conferência da impressão terminar.") } }

    Backend { id: engine; onArrived: json => win.openMany(json); onLook: (dark, calm) => { Theme.systemDark = dark; win.calm = calm } onNotice: text => win.toast(text); onFound: text => { const r = JSON.parse(text); if (win.doc && r.key === win.doc.key && win.reader) { win.reader.setHits(r.hits); if (!r.hits.length) win.toast("Não achei “" + r.text + "”.") } }
        onPrintersJsonChanged: { const r = win.parse(printersJson, { list: [] }); printView.setPrinters(r.list); if (r.error) win.toast("Não consegui falar com as impressoras: " + r.error) } }
    Timer { running: !win.still; repeat: true; interval: win.queueOpen || win.queue.active.length ? 2000 : 10000; onTriggered: engine.refreshQueue() }
    Settings { id: saved; property string theme: "system"; Component.onCompleted: Theme.mode = theme }
    Popup {
        id: more
        x: parent ? parent.width - width : 0
        y: parent ? parent.height + 6 : 0
        padding: 14
        background: Rectangle { radius: 6; color: Theme.bg; border { width: 1; color: Theme.line } }
        contentItem: Column {
            spacing: 6
            Text { text: "Tema"; bottomPadding: 4; font { pixelSize: 16; bold: true } color: Theme.ink }
            Repeater {
                model: [["system", "Igual ao sistema"], ["light", "Claro"], ["dark", "Escuro"]]
                Btn { required property var modelData; width: 200; kind: "line"; on: Theme.mode === modelData[0]; text: modelData[1]; onClicked: { Theme.mode = modelData[0]; saved.theme = modelData[0] } }
            }
        }
    }
    FileDialog { id: picker; title: "Abrir PDF"; fileMode: FileDialog.OpenFiles; nameFilters: ["PDF (*.pdf *.PDF)"]; onAccepted: { for (const f of selectedFiles) win.open(decodeURIComponent(f.toString().replace("file://", ""))) } }
    DropArea { anchors.fill: parent; onDropped: d => { if (win.guarded) { engine.dropped(d.getDataAsString("application/vnd.portal.filetransfer"), JSON.stringify(d.urls.map(u => u.toString()))); return } for (const u of d.urls) win.open(decodeURIComponent(u.toString().replace("file://", ""))) } }

    // Written out, so that they are the same on every desktop.
    Shortcut { sequences: ["Ctrl+O"]; onActivated: win.pick() }
    Shortcut { sequences: ["Ctrl+P"]; onActivated: win.goPrint() }
    Shortcut { sequences: ["Ctrl+W"]; enabled: win.tab >= 0 && !win.printing; onActivated: win.closeTab(win.tab) }
    Shortcut { sequences: ["Escape"]; enabled: win.printing || win.queueOpen; onActivated: { if (win.queueOpen) win.queueOpen = false; else if (win.testing) testView.leave(); else win.leavePrint() } }
    Shortcut { sequences: ["Ctrl+F"]; enabled: !!win.doc; onActivated: { win.leavePrint(); if (!win.printing) { box.forceActiveFocus(); box.selectAll() } } }
    Shortcut { sequences: ["F3"]; onActivated: if (win.reader) win.reader.nextHit(1) }
    Shortcut { sequences: ["Ctrl++", "Ctrl+="]; onActivated: if (win.reader) win.reader.setZoom(1.2) }
    Shortcut { sequences: ["Ctrl+-"]; onActivated: if (win.reader) win.reader.setZoom(1 / 1.2) }
    Shortcut { sequences: ["Ctrl+0"]; onActivated: if (win.reader) win.reader.setMode("whole") }
    Shortcut { sequences: ["PgDown"]; enabled: !win.printing; onActivated: if (win.reader) win.reader.go(win.reader.current + 1) }
    Shortcut { sequences: ["PgUp"]; enabled: !win.printing; onActivated: if (win.reader) win.reader.go(win.reader.current - 1) }

    component QueueButton: Btn { kind: "line"; symbol: "sheets"; on: win.queueOpen; count: win.queue.active.length; text: count ? "Imprimindo" : "Impressões"; onClicked: { win.queueOpen = !win.queueOpen; engine.refreshQueue() } }
    component MoreButton: Btn { symbol: "menu"; leftPadding: 12; rightPadding: 12; Accessible.name: "Mais"; onClicked: { more.parent = this; more.open() } }
    component Gap: Rectangle { Layout.preferredWidth: 1; Layout.preferredHeight: 28; Layout.leftMargin: win.tight ? 1 : 6; Layout.rightMargin: win.tight ? 1 : 6; color: Theme.line }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        Rectangle {
            visible: win.docs.length > 0
            Layout.fillWidth: true
            Layout.preferredHeight: 44
            color: Theme.bar
            Row {
                anchors { left: parent.left; leftMargin: 12; bottom: parent.bottom }
                spacing: 4
                Repeater {
                    model: win.docs
                    Rectangle {
                        id: tabItem
                        required property int index
                        required property var modelData
                        readonly property bool on: index === win.tab
                        width: Math.min(280, (win.width - 40) / win.docs.length - 4)
                        height: 38
                        topLeftRadius: 6
                        topRightRadius: 6
                        color: on ? Theme.bg : tabArea.containsMouse ? Theme.hover : "transparent"
                        MouseArea { id: tabArea; anchors.fill: parent; hoverEnabled: true; acceptedButtons: Qt.LeftButton | Qt.MiddleButton; onClicked: e => e.button === Qt.MiddleButton ? win.closeTab(tabItem.index) : win.read(tabItem.index) }
                        Text { anchors { left: parent.left; leftMargin: 14; right: shut.left; verticalCenter: parent.verticalCenter } text: tabItem.modelData.title; elide: Text.ElideMiddle; font { pixelSize: 16; bold: tabItem.on } color: tabItem.on ? Theme.ink : Theme.soft }
                        Btn { id: shut; anchors { right: parent.right; rightMargin: 3; verticalCenter: parent.verticalCenter } implicitHeight: 32; implicitWidth: 32; leftPadding: 0; rightPadding: 0; text: "×"; Accessible.name: "Fechar " + tabItem.modelData.title; onClicked: win.closeTab(tabItem.index) }
                    }
                }
            }
        }
        RowLayout {
            objectName: "readBar"
            Layout.fillWidth: true
            Layout.leftMargin: 12
            Layout.rightMargin: 12
            Layout.preferredHeight: 64
            Layout.maximumHeight: 64
            visible: !win.printing
            spacing: 4
            Btn { symbol: "open"; compact: win.width < 1200; text: "Abrir"; onClicked: win.pick() }
            Gap { visible: !!win.reader }
            RowLayout {
                visible: !!win.reader
                spacing: 4
                Btn { text: "‹"; font.pixelSize: 20; Accessible.name: "Página anterior"; onClicked: win.reader.go(win.reader.current - 1) }
                TextField {
                    id: pageField
                    implicitWidth: 52
                    implicitHeight: 38
                    horizontalAlignment: Text.AlignHCenter
                    font.pixelSize: 16
                    color: Theme.ink
                    text: win.reader ? win.reader.current + 1 : ""
                    background: Rectangle { radius: 6; color: Theme.bg; border { width: 2; color: pageField.activeFocus ? Theme.link : Theme.edge } }
                    onAccepted: { const n = parseInt(text); if (n) win.reader.go(n - 1); text = Qt.binding(() => win.reader ? win.reader.current + 1 : ""); focus = false }
                    Accessible.name: "Página"
                }
                Text { text: win.reader ? "de " + win.reader.count : ""; font.pixelSize: 16; color: Theme.ink }
                Btn { text: "›"; font.pixelSize: 20; Accessible.name: "Próxima página"; onClicked: win.reader.go(win.reader.current + 1) }
                Gap { }
                Btn { text: "−"; font.pixelSize: 20; Accessible.name: "Diminuir"; onClicked: win.reader.setZoom(1 / 1.2) }
                Text { Layout.preferredWidth: 48; horizontalAlignment: Text.AlignHCenter; text: win.reader ? win.reader.percent() + "%" : ""; font.pixelSize: 16; color: Theme.ink }
                Btn { text: "+"; font.pixelSize: 20; Accessible.name: "Aumentar"; onClicked: win.reader.setZoom(1.2) }
                Btn { symbol: "whole"; compact: win.width < 1440; text: "Página inteira"; on: !!win.reader && win.reader.mode === "whole"; onClicked: win.reader.setMode("whole") }
                Btn { symbol: "width"; compact: win.width < 1440; text: "Largura"; on: !!win.reader && win.reader.mode === "width"; onClicked: win.reader.setMode("width") }
            }
            Item { Layout.fillWidth: true }
            TextField {
                id: box
                property string sent: ""
                visible: !!win.reader
                Layout.fillWidth: true
                Layout.minimumWidth: 90
                Layout.maximumWidth: 220
                implicitHeight: 44
                font.pixelSize: 16
                color: Theme.ink
                placeholderText: "Procurar"
                placeholderTextColor: Theme.soft
                background: Rectangle { radius: 6; color: Theme.bg; border { width: 2; color: box.activeFocus ? Theme.link : Theme.edge } }
                onAccepted: { const id = win.doc.key + text; if (id === sent) win.reader.nextHit(1); else { sent = id; if (text.trim()) engine.search(win.doc.key, text); else win.reader.setHits([]) } }
            }
            QueueButton { Layout.leftMargin: 8 }
            Btn { Layout.leftMargin: 4; leftPadding: win.tight ? 14 : 22; rightPadding: leftPadding; kind: "main"; symbol: "print"; enabled: !!win.doc; text: "Imprimir"; onClicked: win.goPrint() }
            MoreButton { id: menuButton }
        }
        RowLayout {
            objectName: "printBar"
            Layout.fillWidth: true
            Layout.leftMargin: 12
            Layout.rightMargin: 12
            Layout.preferredHeight: 64
            Layout.maximumHeight: 64
            visible: win.printing
            spacing: 12
            Btn { objectName: "backButton"; kind: "line"; symbol: "back"; text: win.testing ? "Voltar para Imprimir" : "Voltar ao PDF"; enabled: !printView.checking; onClicked: { if (win.testing) testView.leave(); else win.leavePrint() } }
            Text { text: win.testing ? "Testar a impressora" : "Imprimir"; font { pixelSize: 20; bold: true } color: Theme.ink }
            Text { Layout.fillWidth: true; text: win.doc && !win.testing ? win.doc.title : ""; elide: Text.ElideMiddle; font.pixelSize: 16; color: Theme.soft }
            QueueButton { }
            MoreButton { }
        }
        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Theme.line }
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Item {
                anchors { fill: parent; rightMargin: prints.visible && !win.listOver ? prints.width : 0 }
                Repeater {
                    id: views
                    model: win.docs
                    ReaderView { required property var modelData; required property int index; anchors.fill: parent; doc: modelData; visible: index === win.tab && !win.printing }
                }
                PrintView { id: printView; anchors.fill: parent; visible: win.printing && !win.testing; backend: engine; doc: null; calm: win.calm; onBack: win.leavePrint(); onTest: win.goTest(); onShowQueue: { win.queueOpen = true; engine.refreshQueue() } }
                TestView { id: testView; objectName: "testView"; anchors.fill: parent; visible: win.testing; backend: engine; guarded: win.guarded; calm: win.calm; onBack: { win.testing = false; printView.resume() } }
                Rectangle {
                    anchors.fill: parent
                    visible: win.docs.length === 0
                    color: Theme.desk
                    Column {
                        anchors.centerIn: parent
                        spacing: 16
                        Text { anchors.horizontalCenter: parent.horizontalCenter; text: "Abra um PDF ou solte o arquivo aqui"; font { pixelSize: 22; bold: true } color: Theme.ink }
                        Btn { anchors.horizontalCenter: parent.horizontalCenter; kind: "main"; leftPadding: 32; rightPadding: 32; text: "Abrir"; onClicked: win.pick() }
                    }
                }
            }
            QueueView { id: prints; objectName: "prints"; visible: win.queueOpen; anchors { top: parent.top; bottom: parent.bottom; right: parent.right; rightMargin: win.listOver ? printView.sideWidth : 0 } width: 380; over: win.listOver; queue: win.queue; onAct: (job, action) => engine.jobAction(job, action); onClosed: win.queueOpen = false }
        }
    }

    Rectangle {
        id: bubble
        visible: false
        anchors { bottom: parent.bottom; bottomMargin: 28; horizontalCenter: parent.horizontalCenter }
        width: Math.min(message.implicitWidth + 40, win.width - 80)
        height: message.implicitHeight + 28
        radius: 6
        color: "#14222e"
        border { width: 1; color: Theme.edge }
        Text { id: message; anchors { fill: parent; margins: 14; leftMargin: 20; rightMargin: 20 } wrapMode: Text.Wrap; font.pixelSize: 16; color: "white" }
        Timer { id: hide; interval: 6000; onTriggered: bubble.visible = false }
    }
    Dialog {
        id: ask
        anchors.centerIn: parent
        modal: true
        title: win.asking ? win.asking.title : ""
        ColumnLayout {
            spacing: 10
            Text { text: win.asking && win.asking.wrong ? "Senha errada. Tente de novo." : "Este PDF tem senha."; font.pixelSize: 16; color: Theme.ink }
            TextField { id: secret; implicitWidth: 300; echoMode: TextInput.Password; font.pixelSize: 16; onAccepted: ask.accept() }
        }
        standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: secret.forceActiveFocus()
        onAccepted: { const a = win.asking; Qt.callLater(() => win.open(a.path, secret.text)) }
    }
}
