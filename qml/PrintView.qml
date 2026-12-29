import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

RowLayout {
    id: view
    required property var backend
    required property var doc
    property var printers: []
    property int page: 0
    property string typed: ""
    property int copies: 1
    // Clockwise turn of the art on the sheet. It only grows, so 270 goes on to 0 without spinning back.
    property int turned: 0
    readonly property int turn: turned % 360
    // Follows "turned", late when moving. A sheet is upright once it reaches the turn it was built with.
    property real angle: 0
    property int spinTime: 250
    property bool calm: false
    property bool grey: false
    property bool more: false
    // "" until the user answers; only asked when 100% would lose something.
    property string size: ""
    property var picks: ({})
    property int queueIndex: 0
    property string paperKey: ""
    property var sheet: null
    // The sheet on screen. It gives way only when the next one is drawn.
    property Item front: null
    property var opened: []
    property string error: ""
    property int at: 0
    property int stage: -1
    property int job: 0
    property string problem: ""
    // Which print the news is about; an older one may still be talking.
    property int run: 0
    property var progress: null
    property bool stopping: false
    // Pages the user agreed to print with the faults the program found in them.
    property var accepted: []
    readonly property var notes: sheet ? sheet.notes : []
    // Faults that only the check before printing found.
    property var found: []
    // Sheet and area that made the check fail.
    property var mark: null
    readonly property int sideWidth: 400
    signal back
    signal showQueue
    signal test
    // What the printer test needs to know, and what an earlier test found.
    readonly property var setup: printer && !printer.error && printer.papers && paper ? { queue: printer.name, device: printer.device || "", model: printer.model || "", ppd: printer.ppd || "", paper: paper, options: chosen(), about: [paperText].concat(qualityText ? ["qualidade " + qualityText.toLowerCase()] : []).join(", ") } : null
    readonly property string paperText: !paper ? "" : [group && group.members.length > 1 ? shortName(printer) : "", paperName(paper.key), label("MediaType")].filter(t => t !== "").join(", ")
    readonly property string qualityText: label("cupsPrintQuality")
    property var tested: null
    // The job went another way than the test page did.
    property bool untested: false
    property bool waiting: false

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
    readonly property var paper: printer && printer.papers ? printer.papers.find(p => p.key === paperKey) || printer.papers[0] : printer ? null : ({ key: "A4", width: 595.28, height: 841.89, left: 8.5, right: 8.5, top: 8.5, bottom: 8.5 })
    readonly property var color: printer && printer.options ? printer.options.ColorModel : null
    readonly property bool canGrey: !!color && color.choices.length > 1 && color.choices.some(c => c[0] === "Gray")
    readonly property bool onlyGrey: !!printer && !!printer.options && (!color || color.choices.every(c => c[0] === "Gray"))
    readonly property bool several: !!doc && doc.sizes.length > 1
    readonly property bool missing: typed.trim() === ""
    readonly property var cutPages: sheet ? sheet.pages.filter(p => p.cut || p.tooBig).map(p => p.page) : []
    property bool losing: false
    property bool tooBig: false
    // False from a change until its sheet arrives; what is on screen must not be printed meanwhile.
    readonly property bool current: !!sheet && sheet.version === version
    property bool late: false
    readonly property bool ready: !!sheet && notes.every(agreed) && !late && !!printer && !printer.error && !missing && error === "" && (!losing || size !== "")
    readonly property bool sending: stage >= 0
    readonly property bool checking: stage >= 0 && stage < 3 && problem === ""
    readonly property int impressions: {
        if (!sheet) return 0
        const two = printer && (picks.Duplex || "None") !== "None"
        return (two ? Math.ceil(sheet.pages.length / 2) : sheet.pages.length) * copies
    }
    readonly property var translated: ({ Stationery: "Papel comum", PhotographicHighGloss: "Foto alto brilho", Photographic: "Foto", PhotographicSemiGloss: "Foto semibrilho", PhotographicGlossy: "Foto brilhante", PhotographicMatte: "Foto fosca", StationeryLetterhead: "Timbrado", Envelope: "Envelope", StationeryCoated: "Papel revestido", Draft: "Rascunho", Normal: "Normal", High: "Alta", None: "Só frente", DuplexNoTumble: "Vira pela borda longa", DuplexTumble: "Vira pela borda curta", Auto: "Automática", Main: "Principal", "com.brotherRecycled": "Reciclado" })
    property int version: 0
    property bool asked: false
    // At rest the sheet is drawn from the pixels the printer gets, where its queue takes them.
    property string finished: ""
    readonly property string wish: visible && current && printer && printer.ppd && paper && doc ? JSON.stringify(Object.assign(request(), { run: 0, copies: 1, accepted: [] })) : ""
    property var building: null
    property var held: null
    readonly property var look: {
        if (!sheet) return null
        const i = Math.min(at, sheet.pages.length - 1), info = sheet.pages[i], p = sheet.paper, colorless = grey || onlyGrey
        return {
            key: sheet.key,
            turned: sheet.turned,
            rotated: info.rotated,
            source: "image://pdf/" + sheet.key + "/" + i + "/p" + (info.rotated ? "t" : "") + (colorless ? "g" : ""),
            width: info.rotated ? p.height : p.width,
            height: info.rotated ? p.width : p.height,
            margin: info.cut || info.tooBig ? p.left : -1,
            several: sheet.pages.length > 1,
            caption: paperName(p.key) + (info.rotated ? " deitada, " : " em pé, ") + (sheet.turned % 360 ? "girada " + sheet.turned % 360 + "°, " : "") + percents() + " do tamanho, " + (colorless ? "em preto e branco" : "colorida")
        }
    }
    spacing: 0

    readonly property var ticked: doc ? numbers(typed, doc.sizes.length) : []
    property int goal: -1
    function numbers(text, total) {
        const out = []
        for (const part of text.split(/[,;]/)) {
            const m = part.trim().match(/^(\d+)(\s*-\s*(\d*))?$/)
            if (!m) continue
            const last = m[2] === undefined ? Number(m[1]) : m[3] ? Number(m[3]) : total
            for (let n = Math.max(1, Number(m[1])); n <= Math.min(total, last); n++) if (out.indexOf(n - 1) < 0) out.push(n - 1)
        }
        return out
    }
    function written(list) {
        const v = list.slice().sort((a, b) => a - b), out = []
        for (let i = 0; i < v.length; i++) {
            let j = i
            while (v[j + 1] === v[j] + 1) j++
            out.push(j > i ? (v[i] + 1) + "-" + (v[j] + 1) : String(v[i] + 1))
            i = j
        }
        return out.join(", ")
    }
    function toggleMore() { more = !more; if (more) reveal.restart() }
    function everything() { return several ? "1-" + doc.sizes.length : "1" }
    function shownPage() { return sheet && sheet.pages[at] ? sheet.pages[at].page - 1 : page }
    function tick(i) {
        const adding = ticked.indexOf(i) < 0
        goal = adding ? i : shownPage()
        typed = written(adding ? ticked.concat([i]) : ticked.filter(n => n !== i))
    }

    function agreed(note) { return note.pages.every(p => accepted.indexOf(p) >= 0) }
    function agree(note, yes) { accepted = yes ? accepted.concat(note.pages) : accepted.filter(p => note.pages.indexOf(p) < 0) }
    function start(d, current) {
        accepted = []
        sheet = null
        doc = d; page = current; goal = current; typed = everything(); copies = 1; size = ""; at = 0; run++; edit()
        spin.stop(); turned = 0; angle = 0
        rebuild(true)
    }
    function edit() { stage = -1; problem = ""; mark = null; found = [] }
    function rotate() { turned += 90; if (calm) angle = turned; else spin.restart() }
    function setPrinters(list) {
        // A new list rebuilds the sheet, which is in use while it prints.
        if (sending) { held = list; return }
        printers = list
        asked = true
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
    function rebuild(fresh) {
        if (!visible || !doc) return
        if (fresh) size = ""
        error = ""
        version++
        // Not "missing": inside onTypedChanged it may still hold the previous answer.
        if (typed.trim() === "" || !paper) { wait.stop(); sheet = null; losing = false; return }
        wait.restart()
    }
    function show() {
        const a = pair.itemAt(0), b = pair.itemAt(1)
        if (!a || !b) return
        const back = front === a ? b : a
        if (!look) { front = null; a.look = null; b.look = null }
        else if (front && front.look.source === look.source) { front.look = look; back.look = null }
        else back.look = look
        swap(back)
    }
    function swap(item) {
        if (item !== front && item.look && item.drawn) {
            const old = front
            front = item
            if (old) old.look = null
        }
        const used = [sheet, pair.itemAt(0).look, pair.itemAt(1).look].map(u => u ? u.key : "")
        for (const key of opened) if (used.indexOf(key) < 0) backend.closeFile(key)
        opened = opened.filter(key => used.indexOf(key) >= 0)
    }
    function label(key) {
        const o = printer && printer.options ? printer.options[key] : null, c = o ? o.choices.find(c => c[0] === picks[key]) : null
        return c ? translated[c[0]] || c[1] || c[0] : ""
    }
    function askTested() { tested = visible && setup ? JSON.parse(backend.testStatus(JSON.stringify(setup))) : null }
    // Back from the test, with every choice as it was.
    function resume() { goal = shownPage(); rebuild(false); askTested() }
    function chosen() {
        const options = []
        for (const k in picks) options.push([k, k === "ColorModel" && canGrey ? (grey ? "Gray" : picks[k] === "Gray" ? color.choices.find(c => c[0] !== "Gray")[0] : picks[k]) : picks[k]])
        return options
    }
    function request() {
        return { run: run, sheet: sheet.key, title: doc.title, queue: printer.name, ppd: printer.ppd, paper: paper.key, copies: copies, options: chosen(), accepted: accepted }
    }
    function send() {
        if (!current) return
        problem = ""; mark = null; found = []; progress = null; stopping = false; untested = false; waiting = false; stage = 0; job = 0; run++
        backend.print(JSON.stringify(request()))
    }
    function shortName(p) { const t = p.info.split(" - ").pop().replace(/^papel /i, "").replace(/ \d+ ?g$/, ""); return t.charAt(0).toUpperCase() + t.slice(1) }
    function paperName(key) { const [a, b] = key.split("."); return ({ Letter: "Carta", Oficio: "Ofício", Legal: "Legal" }[a] || a) + (b === "Borderless" ? " sem borda" : "") }
    function percent(k) { const v = Math.round(k * 100); return v === 100 && k < 1 ? 99 : v }
    function percents() { const v = sheet.pages.map(p => percent(p.scale)); const a = Math.min(...v), b = Math.max(...v); return a === b ? a + "%" : a + "% a " + b + "%" }
    function fitPercents() { const v = sheet ? sheet.pages.map(p => percent(p.fit)) : [100]; return Math.min(...v) + "%" }

    onTypedChanged: rebuild(true)
    onTurnChanged: rebuild(true)
    onPaperKeyChanged: rebuild(true)
    onVisibleChanged: if (!visible) { version++; wait.stop(); sheet = null; show() }
    onLookChanged: { finished = ""; backend.unfinish(); rest.restart(); Qt.callLater(show) }
    onWishChanged: rest.restart()
    onSetupChanged: Qt.callLater(askTested)
    onSendingChanged: if (!sending && held) { const list = held; held = null; setPrinters(list) }

    // Most sheets arrive sooner; the button does not blink for them.
    Timer { interval: 400; repeat: true; running: view.visible && !view.current; onRunningChanged: if (!running) view.late = false; onTriggered: view.late = true }

    Timer {
        id: rest
        interval: 400
        onTriggered: {
            if (!view.wish || !view.look) return
            if (spin.running || !view.front || !view.front.look || view.front.look.source !== view.look.source) { restart(); return }
            const name = view.backend.finish(view.wish)
            view.finished = name ? view.look.source + "/" + name : ""
        }
    }

    NumberAnimation { id: spin; target: view; property: "angle"; to: view.turned; duration: view.spinTime; easing.type: Easing.OutCubic }
    Timer {
        id: wait
        interval: 120
        onTriggered: {
            view.building = { paper: view.paper, turned: view.turned }
            view.backend.buildSheet(JSON.stringify({ version: view.version, doc: view.doc.key, pages: view.typed, paper: view.paper, fit: view.size === "fit", clockwise: view.turn }))
        }
    }
    Connections {
        target: view.backend
        function onSheetReady(text) {
            const r = JSON.parse(text)
            if (r.version !== view.version) { if (r.key) view.backend.closeFile(r.key); return }
            if (r.error) { view.error = r.error; view.sheet = null; view.losing = false; return }
            r.paper = view.building.paper
            r.turned = view.building.turned
            view.opened = view.opened.concat([r.key])
            view.sheet = r
            const wantedAt = view.goal < 0 ? -1 : r.pages.findIndex(p => p.page === view.goal + 1)
            view.goal = -1
            view.at = wantedAt >= 0 ? wantedAt : Math.min(view.at, r.pages.length - 1)
            if (view.size !== "fit") { view.losing = view.cutPages.length > 0; view.tooBig = r.pages.some(p => p.tooBig) }
        }
        function onStep(text) {
            const s = JSON.parse(text)
            if (s.run !== view.run) return
            view.stage = s.step
            view.waiting = !!s.waiting
            view.progress = s.of > 1 ? s : null
            if (s.job) view.job = s.job
            if (s.pdf !== undefined) view.untested = !!view.tested && typeof view.tested.pdf === "boolean" && view.tested.pdf !== s.pdf
        }
        function onTrouble(text) {
            const r = JSON.parse(text)
            if (r.run !== view.run) return
            view.stopping = false
            if (r.cancelled) { view.edit(); return }
            view.found = r.notes || []
            view.problem = r.text || view.found.map(n => n.title + ".\n" + n.text).join("\n")
            if (view.found.length) view.at = Math.max(0, view.sheet.pages.findIndex(p => p.page === view.found[0].pages[0]))
            if (r.area) { view.mark = r; view.at = r.at }
        }
    }

    // Everything about pages is on this side, everything about printing on the other.
    Rectangle {
        Layout.preferredWidth: view.several ? 236 : 148
        Layout.fillHeight: true
        color: Theme.strip
        ColumnLayout {
            anchors.fill: parent
            spacing: 0
            enabled: !view.sending
            ColumnLayout {
                visible: view.several
                Layout.fillWidth: true
                Layout.margins: 16
                spacing: 10
                Text { text: "Páginas para imprimir"; font { pixelSize: 16; bold: true } color: Theme.ink }
                RowLayout {
                    spacing: 8
                    Btn { Layout.fillWidth: true; Layout.preferredWidth: 100; leftPadding: 4; rightPadding: 4; kind: "line"; text: "Todas"; on: !!view.doc && view.ticked.length === view.doc.sizes.length; onClicked: { view.goal = view.shownPage(); view.typed = view.everything() } }
                    Btn { Layout.fillWidth: true; Layout.preferredWidth: 100; leftPadding: 4; rightPadding: 4; kind: "line"; text: "Só a atual"; on: view.ticked.length === 1; onClicked: view.typed = String(view.shownPage() + 1) }
                }
                RowLayout {
                    spacing: 8
                    Text { text: "Números"; font.pixelSize: 16; color: Theme.ink }
                    TextField {
                        id: field
                        Layout.fillWidth: true
                        implicitHeight: 40
                        font.pixelSize: 16
                        color: Theme.ink
                        placeholderText: "1-3, 5"
                        placeholderTextColor: Theme.soft
                        text: view.typed
                        onTextEdited: view.typed = text
                        background: Rectangle { radius: 6; color: Theme.bg; border { width: 2; color: view.error !== "" ? Theme.bad : field.activeFocus ? Theme.link : Theme.edge } }
                        Accessible.name: "Números das páginas"
                    }
                }
            }
            Rectangle { visible: view.several; Layout.fillWidth: true; Layout.preferredHeight: 1; color: Theme.line }
            PageStrip {
                Layout.fillWidth: true
                Layout.fillHeight: true
                doc: view.doc
                ticking: view.several
                chosen: view.ticked
                current: view.shownPage()
                onPicked: i => { if (view.several) view.tick(i) }
            }
        }
        Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: Theme.line }
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.fillHeight: true
        color: Theme.desk
        ColumnLayout {
            anchors { fill: parent; margins: 24 }
            spacing: 14
            Item {
                id: desk
                objectName: "desk"
                Layout.fillWidth: true
                Layout.fillHeight: true
                readonly property var info: view.sheet ? view.sheet.pages[Math.min(view.at, view.sheet.pages.length - 1)] : null
                WheelHandler {
                    property real sum: 0
                    onWheel: e => {
                        sum += e.angleDelta.y
                        if (Math.abs(sum) < 100 || !view.sheet) return
                        view.at = Math.max(0, Math.min(view.sheet.pages.length - 1, view.at + (sum < 0 ? 1 : -1)))
                        sum = 0
                    }
                }
                Repeater {
                    id: pair
                    model: 2
                    Item {
                        id: paper
                        property var look: null
                        readonly property bool drawn: picture.status === Image.Ready || picture.status === Image.Error
                        readonly property real k: look ? Math.min(desk.width / look.width, desk.height / look.height) : 0
                        visible: view.front === paper
                        anchors.centerIn: parent
                        width: look ? look.width * k : 0
                        height: look ? look.height * k : 0
                        onDrawnChanged: view.swap(paper)
                        Rectangle { anchors { fill: parent; topMargin: 6; bottomMargin: -8; leftMargin: 4; rightMargin: -4 } color: "#2814222d" }
                        Rectangle { anchors.fill: parent; color: "white" }
                        // The sheet stays; only the art turns, until the sheet built with that turn is upright.
                        Item {
                            anchors.fill: parent
                            clip: picture.rotation !== 0
                            Image {
                                id: picture
                                objectName: "picture"
                                anchors.fill: parent
                                rotation: paper.look && !view.calm ? view.angle - paper.look.turned : 0
                                asynchronous: true
                                cache: false
                                retainWhileLoading: true
                                source: paper.look ? paper.look.source : ""
                                sourceSize.width: Math.round(paper.width * Screen.devicePixelRatio)
                            }
                            Image {
                                objectName: "exact"
                                anchors.fill: parent
                                visible: status === Image.Ready && picture.rotation === 0
                                asynchronous: true
                                cache: false
                                retainWhileLoading: true
                                source: paper.look && view.finished.startsWith(paper.look.source + "/") ? view.finished : ""
                                sourceSize.width: picture.sourceSize.width
                            }
                        }
                        Rectangle {
                            readonly property real m: paper.look ? paper.look.margin * paper.k : 0
                            visible: !!paper.look && paper.look.margin >= 0
                            anchors.fill: parent
                            color: "transparent"
                            border { width: Math.max(3, m); color: "#d9ffffff" }
                            Rectangle { anchors { fill: parent; margins: parent.m } color: "transparent"; border { width: 2; color: "#a33a00" } }
                        }
                        Rectangle {
                            objectName: "mark"
                            readonly property var part: view.mark && view.mark.at === view.at ? view.mark.area : null
                            // The area is given on the sheet file, which stands upright.
                            readonly property var box: !part || !paper.look ? [0, 0, 0, 0] : paper.look.rotated ? [1 - part[1] - part[3], part[0], part[3], part[2]] : part
                            visible: !!part
                            x: box[0] * paper.width - 8
                            y: box[1] * paper.height - 8
                            width: box[2] * paper.width + 16
                            height: box[3] * paper.height + 16
                            radius: 6
                            color: "transparent"
                            border { width: 4; color: "#c8102e" }
                            Accessible.role: Accessible.Graphic
                            Accessible.name: "Área diferente"
                        }
                    }
                }
                Text {
                    anchors.centerIn: parent
                    width: Math.min(420, parent.width)
                    visible: !view.front
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.Wrap
                    font.pixelSize: 18
                    color: Theme.ink
                    text: view.error !== "" ? view.error : view.missing ? "Marque as páginas na lista à esquerda." : view.paper ? "Montando a folha…" : ""
                }
            }
            RowLayout {
                id: under
                readonly property bool several: !!view.front && view.front.look.several
                Layout.alignment: Qt.AlignHCenter
                spacing: 12
                Btn { visible: under.several; kind: "line"; text: "‹"; Accessible.name: "Folha anterior"; enabled: view.at > 0; onClicked: view.at-- }
                Text { visible: under.several; text: view.sheet ? "Folha " + (view.at + 1) + " de " + view.sheet.pages.length + (desk.info && desk.info.page !== view.at + 1 ? " (página " + desk.info.page + ")" : "") : ""; font { pixelSize: 17; bold: true } color: Theme.ink }
                Btn { visible: under.several; kind: "line"; text: "›"; Accessible.name: "Próxima folha"; enabled: !!view.sheet && view.at < view.sheet.pages.length - 1; onClicked: view.at++ }
                Btn { objectName: "turnButton"; kind: "line"; symbol: "turn"; text: "Girar"; Accessible.name: "Girar 90 graus no sentido horário"; enabled: !!view.front && !view.sending; onClicked: view.rotate() }
            }
            Text {
                Layout.fillWidth: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                font { pixelSize: 18; bold: true }
                color: Theme.ink
                objectName: "caption"
                text: !view.front ? " " : view.late ? "Montando a folha…" : view.front.look.caption
            }
        }
    }

    Rectangle {
        Layout.preferredWidth: view.sideWidth
        Layout.fillHeight: true
        color: Theme.bg

        ColumnLayout {
            anchors { fill: parent; margins: 24 }
            visible: !view.sending
            spacing: 14
            Flickable {
                id: scroller
                objectName: "scroller"
                Timer { id: reveal; interval: 30; onTriggered: scroller.contentY = Math.max(0, scroller.contentHeight - scroller.height) }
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
                    component Head: Text { font { pixelSize: 16; bold: true } color: Theme.ink }
                    component Tested: RowLayout {
                        readonly property string state4: view.tested ? view.tested.state : "never"
                        Layout.fillWidth: true
                        spacing: 8
                        Text {
                            objectName: "testedText"
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            font.pixelSize: 16
                            color: parent.state4 === "verified" || parent.state4 === "position" ? Theme.good : parent.state4 === "wrong" ? Theme.bad : Theme.soft
                            text: ({ never: "Nunca testada", verified: "Conferida", position: "Conferida, menos a posição", changed: "Mudou desde o teste", wrong: "Saiu errada no teste" })[parent.state4]
                        }
                        Btn { kind: "link"; rightPadding: 0; text: parent.state4 === "never" ? "Testar" : "Testar de novo"; onClicked: view.test() }
                    }

                    Rectangle {
                        visible: view.asked && view.printers.length === 0
                        Layout.fillWidth: true
                        Layout.preferredHeight: none.implicitHeight + 32
                        radius: 6
                        color: Theme.warn
                        ColumnLayout {
                            id: none
                            anchors { left: parent.left; right: parent.right; top: parent.top; margins: 16 }
                            spacing: 8
                            Text { text: "Este computador não tem impressora"; Layout.fillWidth: true; wrapMode: Text.Wrap; font { pixelSize: 18; bold: true } color: Theme.ink }
                            Text { text: "Você pode ver como a folha vai ficar. Para imprimir, adicione uma impressora."; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: Theme.ink }
                            Btn { kind: "line"; text: "Adicionar impressora"; onClicked: view.backend.addPrinter() }
                            Btn { kind: "link"; leftPadding: 0; text: "Procurar de novo"; onClicked: view.backend.loadPrinters() }
                        }
                    }
                    Repeater {
                        model: view.notes
                        Rectangle {
                            id: note
                            required property var modelData
                            Layout.fillWidth: true
                            Layout.preferredHeight: doubt.implicitHeight + 32
                            radius: 6
                            color: Theme.warn
                            ColumnLayout {
                                id: doubt
                                anchors { left: parent.left; right: parent.right; top: parent.top; margins: 16 }
                                spacing: 8
                                Text { text: note.modelData.title; Layout.fillWidth: true; wrapMode: Text.Wrap; font { pixelSize: 18; bold: true } color: Theme.ink }
                                Text { text: note.modelData.text; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: Theme.ink }
                                Btn { kind: "line"; text: "Imprimir assim mesmo"; on: view.agreed(note.modelData); onClicked: view.agree(note.modelData, !on) }
                            }
                        }
                    }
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
                        Tested { visible: !!view.setup }
                    }
                    ColumnLayout {
                        visible: view.printers.length > 0 && (view.groups.length > 1 || (!!view.group && view.group.members.length === 1))
                        Layout.fillWidth: true
                        spacing: 8
                        Head { text: "Impressora" }
                        Pick {
                            Layout.fillWidth: true
                            model: view.groups.map(g => ({ key: g.members[0], label: g.label }))
                            currentIndex: view.groups.indexOf(view.group)
                            onActivated: i => view.chooseQueue(view.groups[i].members.find(m => view.printers[m].default) ?? view.groups[i].members[0])
                        }
                        Text { visible: !!view.printer && !!view.printer.error; text: view.printer ? view.printer.error || "" : ""; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: Theme.bad }
                        Tested { visible: !!view.setup && !!view.group && view.group.members.length === 1 }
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
                                color: Theme.bg
                                border { width: 2; color: Theme.edge }
                                RowLayout {
                                    anchors { fill: parent; margins: 2 }
                                    spacing: 0
                                    Btn { text: "−"; implicitHeight: 42; Accessible.name: "Menos uma cópia"; enabled: view.copies > 1; onClicked: view.copies-- }
                                    TextInput {
                                        Layout.fillWidth: true
                                        horizontalAlignment: Text.AlignHCenter
                                        font { pixelSize: 18; bold: true }
                                        color: Theme.ink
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
                            color: Theme.soft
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
                                color: on ? Theme.on : cardArea.containsMouse ? Theme.hover : Theme.bg
                                border { width: activeFocus ? 3 : 2; color: activeFocus ? "#f0a500" : on ? Theme.link : Theme.edge }
                                activeFocusOnTab: true
                                function choose() { if (view.size === modelData[0]) return; const was = view.size === "fit"; view.size = modelData[0]; if (was || view.size === "fit") view.rebuild(false) }
                                Keys.onSpacePressed: choose()
                                Accessible.role: Accessible.RadioButton
                                Accessible.name: modelData[1]
                                Column {
                                    anchors { left: parent.left; leftMargin: 14; verticalCenter: parent.verticalCenter }
                                    Text { text: card.modelData[1]; font { pixelSize: 16; bold: true } color: Theme.ink }
                                    Text { text: card.modelData[2]; font.pixelSize: 15; color: Theme.soft }
                                }
                                MouseArea { id: cardArea; anchors.fill: parent; hoverEnabled: true; onClicked: card.choose() }
                            }
                        }
                    }
                    RowLayout {
                        spacing: 4
                        Btn { objectName: "moreButton"; kind: "link"; leftPadding: 0; visible: !!view.printer && !!view.printer.options; text: view.more ? "Menos opções" : "Mais opções"; onClicked: view.toggleMore() }
                    }
                    GridLayout {
                        visible: view.more && !!view.printer && !!view.printer.options
                        columns: 2
                        columnSpacing: 12
                        rowSpacing: 8
                        Text { text: "Folha"; font.pixelSize: 16; color: Theme.ink }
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
                                Text { Layout.preferredWidth: 100; text: extra.modelData[1]; font.pixelSize: 16; color: Theme.ink }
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
                color: Theme.soft
                text: view.missing || view.error !== "" ? "Falta escolher as páginas." : !view.notes.every(view.agreed) ? "Falta responder ao aviso acima." : view.losing && view.size === "" ? "Falta escolher o tamanho." : ""
                visible: text !== ""
            }
            RowLayout {
                spacing: 10
                Btn { kind: "line"; implicitHeight: 60; leftPadding: 18; rightPadding: 18; text: "Cancelar"; onClicked: view.back() }
                Btn {
                    objectName: "printButton"
                    Layout.fillWidth: true
                    implicitHeight: 60
                    font.pixelSize: 18
                    kind: "main"
                    symbol: "print"
                    enabled: view.ready
                    text: "Imprimir " + (view.impressions === 1 || view.impressions === 0 ? "1 folha" : view.impressions + " folhas")
                    onClicked: view.send()
                }
            }
        }

        ColumnLayout {
            anchors { fill: parent; margins: 24 }
            visible: view.sending
            spacing: 18
            Text { text: view.problem !== "" ? "Impressão parada" : view.stage === 4 ? "Impressão terminada" : "Imprimindo"; font { pixelSize: 22; bold: true } color: Theme.ink }
            Repeater {
                model: ["Impressora ligada e sem aviso de erro", "Folha igual ao PDF e à tela", "Ajustes conferidos na fila", "Impressora terminou"]
                RowLayout {
                    required property string modelData
                    required property int index
                    readonly property bool done: view.stage > index
                    readonly property bool now: view.stage === index
                    spacing: 12
                    Text { Layout.preferredWidth: 64; text: done ? "Certo" : now ? (view.problem !== "" ? "Parou" : "Agora") : "Falta"; font { pixelSize: 16; bold: true } color: done ? Theme.good : now ? (view.problem !== "" ? Theme.bad : Theme.link) : Theme.soft }
                    Text { text: modelData; font.pixelSize: 16; color: Theme.ink }
                }
            }
            Text {
                objectName: "progress"
                visible: view.checking && !!view.progress
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                font.pixelSize: 16
                color: Theme.soft
                text: view.progress ? ({ pixels: "Desenhando para a impressora, página ", cups: "Conferindo o que vai para a impressora, página " }[view.progress.pass] || "Conferindo página ") + view.progress.page + " de " + view.progress.of : ""
            }
            Rectangle {
                visible: view.problem !== ""
                Layout.fillWidth: true
                Layout.preferredHeight: why.implicitHeight + 32
                radius: 6
                color: Theme.warn
                Text { id: why; anchors { fill: parent; margins: 16 } wrapMode: Text.Wrap; font.pixelSize: 17; color: Theme.ink; text: view.problem + (view.stage < 3 ? "\nNada foi impresso." : "") }
            }
            Text { visible: view.stage === 3 && view.problem === ""; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: Theme.soft; text: (view.waiting ? "Esperando a impressão anterior terminar.\n" : "") + "Pode voltar ao PDF. A impressão continua e aparece na fila." }
            Text { visible: view.untested && view.problem === ""; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: Theme.soft; text: "Esta impressão foi por um caminho que o teste da impressora não conferiu. Olhe a primeira folha." }
            Item { Layout.fillHeight: true }
            Btn { visible: view.found.length > 0; Layout.fillWidth: true; implicitHeight: 48; kind: "line"; text: "Imprimir assim mesmo"; onClicked: { for (const n of view.found) view.agree(n, true); view.send() } }
            Btn { visible: view.problem !== "" && view.stage < 3 && view.found.length === 0; Layout.fillWidth: true; implicitHeight: 60; font.pixelSize: 20; kind: "main"; text: "Conferir de novo"; onClicked: view.send() }
            Btn { visible: view.stage === 3 && view.problem === ""; Layout.fillWidth: true; kind: "danger"; implicitHeight: 48; text: "Cancelar impressão"; onClicked: view.backend.jobAction(view.job, "cancel") }
            Btn { visible: view.checking; Layout.fillWidth: true; kind: "danger"; implicitHeight: 48; enabled: !view.stopping; text: view.stopping ? "Parando…" : "Cancelar"; onClicked: { view.stopping = true; view.backend.cancelPrint(view.run) } }
            Btn { visible: !view.checking; Layout.fillWidth: true; kind: view.stage >= 3 && view.problem === "" ? "main" : "line"; implicitHeight: 48; symbol: "back"; text: "Voltar ao PDF"; onClicked: view.back() }
            Btn { visible: view.stage >= 3; Layout.fillWidth: true; kind: "line"; implicitHeight: 48; text: "Ver impressões"; onClicked: view.showQueue() }
            Btn { visible: view.problem !== "" || view.stage === 4; Layout.fillWidth: true; kind: "line"; implicitHeight: 48; text: "Mudar os ajustes"; onClicked: view.edit() }
        }
    }
}
