import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: panel
    property var queue: ({ active: [], done: [] })
    signal act(int job, string action)
    readonly property var names: ({ "pending": "Esperando", "pending-held": "Pausada", "processing": "Imprimindo", "processing-stopped": "Parada", "completed": "Terminou", "canceled": "Cancelada", "aborted": "Falhou" })
    color: "#ffffff"

    Rectangle { width: 1; height: parent.height; color: "#b4c0c9" }
    Flickable {
        anchors { fill: parent; leftMargin: 24; rightMargin: 16 }
        contentHeight: column.height + 40
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { }
        ColumnLayout {
            id: column
            y: 20
            width: parent.width - 12
            spacing: 14
            Text { text: "Fila de impressão"; font { pixelSize: 20; bold: true } color: "#14222d" }
            Text { visible: !!panel.queue.error; text: "Não consegui ler a fila: " + (panel.queue.error || ""); Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: "#8f3200" }
            Text { visible: !panel.queue.error && panel.queue.active.length === 0; text: "Nada imprimindo agora."; font.pixelSize: 16; color: "#41525f" }
            Repeater {
                model: panel.queue.active
                ColumnLayout {
                    id: item
                    required property var modelData
                    readonly property bool held: modelData.state === "pending-held"
                    Layout.fillWidth: true
                    spacing: 12
                    RowLayout {
                        spacing: 14
                        Rectangle {
                            visible: item.modelData.sheet
                            Layout.preferredWidth: 84
                            Layout.preferredHeight: 119
                            Layout.alignment: Qt.AlignTop
                            border.color: "#9aa8b3"
                            Image { anchors { fill: parent; margins: 1 } fillMode: Image.PreserveAspectFit; asynchronous: true; source: item.modelData.sheet ? "image://pdf/job" + item.modelData.id + "/0/p" : ""; sourceSize.width: 168 }
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text { text: item.modelData.title || "Sem nome"; Layout.fillWidth: true; wrapMode: Text.Wrap; maximumLineCount: 2; elide: Text.ElideRight; font { pixelSize: 16; bold: true } color: "#14222d" }
                            Text { text: panel.names[item.modelData.state] || item.modelData.state; font { pixelSize: 16; bold: true } color: item.modelData.state === "processing" ? "#0b5394" : "#41525f" }
                            Text { visible: !!item.modelData.message; text: item.modelData.message || ""; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 16; color: "#8f3200" }
                            Text { text: item.modelData.printer + (item.modelData.sheets ? ", " + (item.modelData.sheets * Math.max(1, Number(item.modelData.copies) || 1)) + " página(s)" : "") + (item.modelData.mine ? "" : ", de " + item.modelData.user); Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 15; color: "#41525f" }
                            RowLayout {
                                spacing: 8
                                Btn { kind: "danger"; text: "Cancelar"; onClicked: panel.act(item.modelData.id, "cancel") }
                                Btn { kind: "line"; visible: item.modelData.state.indexOf("pending") === 0; text: item.held ? "Continuar" : "Pausar"; onClicked: panel.act(item.modelData.id, item.held ? "release" : "hold") }
                            }
                        }
                    }
                    Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: "#d3dbe1" }
                }
            }
            Text { visible: panel.queue.active.length > 0; text: "Ao cancelar, a folha que já entrou na impressora pode terminar de sair."; Layout.fillWidth: true; wrapMode: Text.Wrap; font.pixelSize: 15; color: "#41525f" }
            Text { visible: panel.queue.done.length > 0; text: "Últimas impressões"; font { pixelSize: 16; bold: true } color: "#14222d" }
            Repeater {
                model: panel.queue.done
                RowLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: 12
                    Text { text: modelData.title || "Sem nome"; Layout.fillWidth: true; elide: Text.ElideRight; font.pixelSize: 16; color: "#14222d" }
                    Text { text: panel.names[modelData.state] || modelData.state; font.pixelSize: 16; color: modelData.state === "aborted" ? "#8f3200" : "#41525f" }
                }
            }
        }
    }
}
