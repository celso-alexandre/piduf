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
    property bool queueOpen: false
    property var asking: null
    property bool still: false
    readonly property var doc: docs[tab] || null
    readonly property var reader: doc && views.count > tab ? views.itemAt(tab) : null
    readonly property var queue: parse(engine.queueJson, { active: [], done: [] })
    width: 1280
    height: 860
    minimumWidth: 1000
    minimumHeight: 640
    visible: true
    color: "#ffffff"
    title: doc ? doc.title : ""
    palette { window: "#ffffff"; windowText: "#14222d"; base: "#ffffff"; text: "#14222d"; button: "#ffffff"; buttonText: "#14222d"; highlight: "#0b5394"; highlightedText: "#ffffff" }

    function parse(text, fallback) { try { return text ? JSON.parse(text) : fallback } catch (e) { return fallback } }
    function open(path, password) {
        const known = docs.findIndex(d => d.path === path)
        if (known >= 0) { tab = known; return }
        const r = JSON.parse(engine.openFile(path, password || ""))
        if (r.password) { asking = { path: path, title: r.title, wrong: !!password }; secret.text = ""; ask.open(); return }
        if (r.error) { toast("Não consegui abrir " + r.title + ": " + r.error); return }
        docs = docs.concat([r])
        tab = docs.length - 1
    }
    function openMany(text) { if (printView.checking) return; const list = parse(text, []); if (list.length) leavePrint(); for (const p of list) open(p); raise(); requestActivate() }
    function closeTab(i) {
        if (printing) return
        const gone = docs[i]
        docs = docs.filter((_, n) => n !== i)
        if (tab >= docs.length || i < tab) tab--
        if (tab < 0 && docs.length) tab = 0
        engine.closeFile(gone.key)
    }
    function leavePrint() { if (!printView.checking) printing = false }
    function goPrint() {
        if (!doc || printing) return
        const page = reader ? reader.current : 0
        printing = true
        printView.start(doc, page)
        engine.loadPrinters()
    }
    function toast(text) { message.text = text; bubble.visible = true; hide.restart() }
    Timer { id: settle; interval: 900; onTriggered: { printView.size = "fit"; printView.rebuild(false); printView.grey = true } }
    function demo(view) {
        const m = 8.5, a4 = { key: "A4", width: 595.28, height: 841.89, left: m, right: m, top: m, bottom: m }
        const make = (n, info, media, def) => ({ name: n, info: info, model: "Epson L4260", device: "x", "default": def, ppd: "", paper: "A4", papers: [a4], options: { MediaType: { "default": media, choices: [["Stationery", ""], ["PhotographicHighGloss", ""]] }, ColorModel: { "default": "RGB", choices: [["Gray", ""], ["RGB", ""]] }, Duplex: { "default": "None", choices: [["None", ""], ["DuplexNoTumble", ""]] } } })
        if (view.indexOf("print") === 0) {
            printing = true
            printView.start(doc, 0)
            printView.setPrinters([make("a", "Epson - papel brilhante", "PhotographicHighGloss", true), make("b", "Epson - papel comum", "Stationery", false), make("c", "Epson - papel diplomata 180g", "Stationery", false)])
            if (view === "print-range") { printView.range = "some"; printView.typed = "2-3" }
            if (view === "print-fit") settle.start()
            if (view === "print-more") printView.more = true
            if (view === "print-stop") { printView.stage = 0; printView.problem = "A impressora está sem papel." }
        }
        still = true
        if (view === "queue") { queueOpen = true; engine.queueJson = JSON.stringify({ active: [{ id: 1, title: "convite.pdf", state: "processing", printer: "Epson - papel brilhante", mine: true, copies: "1", sheets: 1, sheet: false }, { id: 2, title: "cartões.pdf", state: "pending-held", printer: "Epson - papel comum", mine: true, copies: "2", sheets: 2, sheet: false }], done: [{ id: 0, title: "etiquetas.pdf", state: "completed" }] }) }
        if (view === "find") { box.text = "a"; engine.search(doc.key, "a") }
    }

    Component.onCompleted: { openMany(engine.arguments()); engine.refreshQueue() }
    onClosing: e => { if (printView.checking) { e.accepted = false; toast("Espere a conferência da impressão terminar.") } }

    Backend { id: engine; onNotice: text => win.toast(text); onFound: text => { const r = JSON.parse(text); if (win.doc && r.key === win.doc.key && win.reader) { win.reader.setHits(r.hits); if (!r.hits.length) win.toast("Não achei “" + r.text + "”.") } }
        onPrintersJsonChanged: { const r = win.parse(printersJson, { list: [] }); printView.setPrinters(r.list); if (r.error) win.toast("Não consegui falar com as impressoras: " + r.error) } }
    Timer { running: !win.still; repeat: true; interval: win.queueOpen || win.queue.active.length ? 2000 : 10000; onTriggered: engine.refreshQueue() }
    FileDialog { id: picker; title: "Abrir PDF"; fileMode: FileDialog.OpenFiles; nameFilters: ["PDF (*.pdf *.PDF)"]; onAccepted: { for (const f of selectedFiles) win.open(decodeURIComponent(f.toString().replace("file://", ""))) } }
    DropArea { anchors.fill: parent; onDropped: d => { for (const u of d.urls) win.open(decodeURIComponent(u.toString().replace("file://", ""))) } }

    Shortcut { sequences: [StandardKey.Open]; onActivated: picker.open() }
    Shortcut { sequences: [StandardKey.Print]; onActivated: win.goPrint() }
    Shortcut { sequences: ["Ctrl+W"]; enabled: win.tab >= 0 && !win.printing; onActivated: win.closeTab(win.tab) }
    Shortcut { sequences: ["Escape"]; enabled: win.printing; onActivated: win.leavePrint() }
    Shortcut { sequences: [StandardKey.Find]; enabled: !win.printing; onActivated: { box.forceActiveFocus(); box.selectAll() } }
    Shortcut { sequences: ["F3"]; onActivated: if (win.reader) win.reader.nextHit(1) }
    Shortcut { sequences: ["Ctrl++", "Ctrl+="]; onActivated: if (win.reader) win.reader.setZoom(1.2) }
    Shortcut { sequences: ["Ctrl+-"]; onActivated: if (win.reader) win.reader.setZoom(1 / 1.2) }
    Shortcut { sequences: ["Ctrl+0"]; onActivated: if (win.reader) win.reader.setMode("whole") }
    Shortcut { sequences: ["PgDown"]; enabled: !win.printing; onActivated: if (win.reader) win.reader.go(win.reader.current + 1) }
    Shortcut { sequences: ["PgUp"]; enabled: !win.printing; onActivated: if (win.reader) win.reader.go(win.reader.current - 1) }

    component QueueButton: Btn { kind: "line"; on: win.queueOpen; text: win.queue.active.length ? "Fila (" + win.queue.active.length + ")" : "Fila"; onClicked: { win.queueOpen = !win.queueOpen; engine.refreshQueue() } }
    component Gap: Rectangle { Layout.preferredWidth: 1; Layout.preferredHeight: 28; Layout.leftMargin: 6; Layout.rightMargin: 6; color: "#b4c0c9" }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        Rectangle {
            visible: !win.printing && win.docs.length > 0
            Layout.fillWidth: true
            Layout.preferredHeight: 44
            color: "#dde3e8"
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
                        color: on ? "#ffffff" : tabArea.containsMouse ? "#eaeff3" : "transparent"
                        MouseArea { id: tabArea; anchors.fill: parent; hoverEnabled: true; acceptedButtons: Qt.LeftButton | Qt.MiddleButton; onClicked: e => e.button === Qt.MiddleButton ? win.closeTab(tabItem.index) : win.tab = tabItem.index }
                        Text { anchors { left: parent.left; leftMargin: 14; right: shut.left; verticalCenter: parent.verticalCenter } text: tabItem.modelData.title; elide: Text.ElideMiddle; font { pixelSize: 16; bold: tabItem.on } color: tabItem.on ? "#14222d" : "#41525f" }
                        Btn { id: shut; anchors { right: parent.right; rightMargin: 3; verticalCenter: parent.verticalCenter } implicitHeight: 32; implicitWidth: 32; leftPadding: 0; rightPadding: 0; text: "×"; Accessible.name: "Fechar " + tabItem.modelData.title; onClicked: win.closeTab(tabItem.index) }
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 12
            Layout.rightMargin: 12
            Layout.preferredHeight: 64
            Layout.maximumHeight: 64
            visible: !win.printing
            spacing: 4
            Btn { text: "Abrir"; onClicked: picker.open() }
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
                    color: "#14222d"
                    text: win.reader ? win.reader.current + 1 : ""
                    background: Rectangle { radius: 6; border { width: 2; color: pageField.activeFocus ? "#0b5394" : "#9aa8b3" } }
                    onAccepted: { const n = parseInt(text); if (n) win.reader.go(n - 1); text = Qt.binding(() => win.reader ? win.reader.current + 1 : ""); focus = false }
                    Accessible.name: "Página"
                }
                Text { text: win.reader ? "de " + win.reader.count : ""; font.pixelSize: 16; color: "#14222d" }
                Btn { text: "›"; font.pixelSize: 20; Accessible.name: "Próxima página"; onClicked: win.reader.go(win.reader.current + 1) }
                Gap { }
                Btn { text: "−"; font.pixelSize: 20; Accessible.name: "Diminuir"; onClicked: win.reader.setZoom(1 / 1.2) }
                Text { Layout.preferredWidth: 48; horizontalAlignment: Text.AlignHCenter; text: win.reader ? win.reader.percent() + "%" : ""; font.pixelSize: 16; color: "#14222d" }
                Btn { text: "+"; font.pixelSize: 20; Accessible.name: "Aumentar"; onClicked: win.reader.setZoom(1.2) }
                Btn { text: "Página inteira"; on: !!win.reader && win.reader.mode === "whole"; onClicked: win.reader.setMode("whole") }
                Btn { text: "Largura"; on: !!win.reader && win.reader.mode === "width"; onClicked: win.reader.setMode("width") }
            }
            Item { Layout.fillWidth: true }
            TextField {
                id: box
                property string sent: ""
                visible: !!win.reader
                implicitWidth: 190
                implicitHeight: 44
                font.pixelSize: 16
                color: "#14222d"
                placeholderText: "Procurar"
                placeholderTextColor: "#5b6a76"
                background: Rectangle { radius: 6; border { width: 2; color: box.activeFocus ? "#0b5394" : "#9aa8b3" } }
                onAccepted: { const id = win.doc.key + text; if (id === sent) win.reader.nextHit(1); else { sent = id; if (text.trim()) engine.search(win.doc.key, text); else win.reader.setHits([]) } }
            }
            QueueButton { Layout.leftMargin: 8 }
            Btn { Layout.leftMargin: 4; leftPadding: 28; rightPadding: 28; kind: "main"; enabled: !!win.doc; text: "Imprimir"; onClicked: win.goPrint() }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 12
            Layout.rightMargin: 12
            Layout.preferredHeight: 64
            Layout.maximumHeight: 64
            visible: win.printing
            spacing: 12
            Btn { kind: "link"; text: "Voltar ao PDF"; enabled: !printView.checking; onClicked: win.leavePrint() }
            Text { text: "Imprimir"; font { pixelSize: 20; bold: true } color: "#14222d" }
            Text { Layout.fillWidth: true; text: win.doc ? win.doc.title : ""; elide: Text.ElideMiddle; font.pixelSize: 16; color: "#41525f" }
            QueueButton { }
        }
        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: "#b4c0c9" }
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0
            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Repeater {
                    id: views
                    model: win.docs
                    ReaderView { required property var modelData; required property int index; anchors.fill: parent; doc: modelData; visible: index === win.tab && !win.printing }
                }
                PrintView { id: printView; anchors.fill: parent; visible: win.printing; backend: engine; doc: null; onShowQueue: { win.queueOpen = true; engine.refreshQueue() } }
                Rectangle {
                    anchors.fill: parent
                    visible: win.docs.length === 0
                    color: "#c9d2d9"
                    Column {
                        anchors.centerIn: parent
                        spacing: 16
                        Text { anchors.horizontalCenter: parent.horizontalCenter; text: "Abra um PDF ou solte o arquivo aqui"; font { pixelSize: 22; bold: true } color: "#14222d" }
                        Btn { anchors.horizontalCenter: parent.horizontalCenter; kind: "main"; leftPadding: 32; rightPadding: 32; text: "Abrir"; onClicked: picker.open() }
                    }
                }
            }
            QueueView { visible: win.queueOpen; Layout.preferredWidth: 380; Layout.fillHeight: true; queue: win.queue; onAct: (job, action) => engine.jobAction(job, action) }
        }
    }

    Rectangle {
        id: bubble
        visible: false
        anchors { bottom: parent.bottom; bottomMargin: 28; horizontalCenter: parent.horizontalCenter }
        width: Math.min(message.implicitWidth + 40, win.width - 80)
        height: message.implicitHeight + 28
        radius: 6
        color: "#14222d"
        Text { id: message; anchors { fill: parent; margins: 14; leftMargin: 20; rightMargin: 20 } wrapMode: Text.Wrap; font.pixelSize: 16; color: "#ffffff" }
        Timer { id: hide; interval: 6000; onTriggered: bubble.visible = false }
    }
    Dialog {
        id: ask
        anchors.centerIn: parent
        modal: true
        title: win.asking ? win.asking.title : ""
        ColumnLayout {
            spacing: 10
            Text { text: win.asking && win.asking.wrong ? "Senha errada. Tente de novo." : "Este PDF tem senha."; font.pixelSize: 16; color: "#14222d" }
            TextField { id: secret; implicitWidth: 300; echoMode: TextInput.Password; font.pixelSize: 16; onAccepted: ask.accept() }
        }
        standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: secret.forceActiveFocus()
        onAccepted: { const a = win.asking; Qt.callLater(() => win.open(a.path, secret.text)) }
    }
}
