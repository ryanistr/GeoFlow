pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Item {
    id: pane

    required property Theme theme
    required property var tr
    required property string side
    required property string title
    required property int countValue
    required property string chipLabel
    required property string folderPath
    required property var rows
    required property bool busy
    property bool allowScan: false
    property bool allowMove: true
    property bool collapsed: false

    signal actionOpenFile(string path, string name)
    signal actionRename(string path, string name)
    signal actionMove(string path, string name)
    signal actionDelete(string path, string name, bool isDir, int childCount)
    signal actionClearAll()
    signal actionScan()

    readonly property int _rowCount: rows ? rows.length : 0

    implicitWidth: 308
    implicitHeight: rootCol.implicitHeight
    clip: true

    function _t(key, fallback) {
        return (pane.tr && pane.tr[key]) ? pane.tr[key] : fallback;
    }

    function _entryTooltip(item) {
        if (!item || !item.path) return "";
        if (!item.isDir) {
            const lower = item.path.toLowerCase();
            if (lower.endsWith(".kmz") || lower.endsWith(".kml")) {
                return item.path + "\n" + _t("open_in_gis_tip", "Click to open in the default GIS app");
            }
        }
        return item.path;
    }

    component ChevronCanvas: Canvas {
        id: chev
        property bool open: false
        property color strokeColor: pane.theme.paperFaint

        implicitWidth: 10
        implicitHeight: 10
        rotation: open ? 90 : 0

        Behavior on rotation {
            NumberAnimation {
                duration: 140
                easing.type: Easing.OutCubic
            }
        }

        onStrokeColorChanged: requestPaint()
        onWidthChanged: requestPaint()
        onHeightChanged: requestPaint()
        onAvailableChanged: if (available) requestPaint()

        onPaint: {
            const ctx = getContext("2d");
            ctx.clearRect(0, 0, width, height);
            const cx = width / 2.0;
            const cy = height / 2.0;
            const r = width * 0.22;
            ctx.strokeStyle = strokeColor;
            ctx.lineWidth = 1.5;
            ctx.lineCap = "round";
            ctx.lineJoin = "round";
            ctx.beginPath();
            ctx.moveTo(cx - r * 0.6, cy - r * 1.2);
            ctx.lineTo(cx + r * 0.6, cy);
            ctx.lineTo(cx - r * 0.6, cy + r * 1.2);
            ctx.stroke();
        }
    }

    component VectorGlyph: Canvas {
        id: glyph
        property string kind: "folder"
        property color strokeColor: pane.theme.paperFaint
        property real strokeWidth: 1.3

        implicitWidth: 14
        implicitHeight: 14

        onKindChanged: requestPaint()
        onStrokeColorChanged: requestPaint()
        onStrokeWidthChanged: requestPaint()
        onWidthChanged: requestPaint()
        onHeightChanged: requestPaint()
        onAvailableChanged: if (available) requestPaint()

        onPaint: {
            const ctx = getContext("2d");
            ctx.clearRect(0, 0, width, height);
            const s = Math.min(width, height) / 16.0;
            const ox = width / 2.0 - 8.0 * s;
            const oy = height / 2.0 - 8.0 * s;
            function px(x) { return ox + x * s; }
            function py(y) { return oy + y * s; }

            ctx.strokeStyle = strokeColor;
            ctx.lineWidth = strokeWidth;
            ctx.lineCap = "round";
            ctx.lineJoin = "round";

            if (kind === "refresh") {
                ctx.beginPath();
                ctx.arc(px(8), py(8), 5.0 * s, -60 * Math.PI / 180, -350 * Math.PI / 180, true);
                ctx.stroke();

                ctx.beginPath();
                ctx.moveTo(px(10.2), py(1.8));
                ctx.lineTo(px(10.6), py(4.8));
                ctx.lineTo(px(13.4), py(4.0));
                ctx.stroke();
            } else if (kind === "folder") {
                ctx.beginPath();
                ctx.moveTo(px(2), py(4.5));
                ctx.lineTo(px(2), py(13));
                ctx.lineTo(px(14), py(13));
                ctx.lineTo(px(14), py(5.5));
                ctx.lineTo(px(7.6), py(5.5));
                ctx.lineTo(px(6.2), py(3));
                ctx.lineTo(px(2), py(3));
                ctx.closePath();
                ctx.stroke();
            } else if (kind === "file") {
                ctx.beginPath();
                ctx.moveTo(px(4), py(2));
                ctx.lineTo(px(9.5), py(2));
                ctx.lineTo(px(12.5), py(5));
                ctx.lineTo(px(12.5), py(14));
                ctx.lineTo(px(4), py(14));
                ctx.closePath();
                ctx.stroke();

                ctx.beginPath();
                ctx.moveTo(px(9.5), py(2));
                ctx.lineTo(px(9.5), py(5));
                ctx.lineTo(px(12.5), py(5));
                ctx.stroke();
            }
        }
    }

    component PaneToolTip: ToolTip {
        id: tip
        delay: 500
        margins: 6
        topPadding: pane.theme.spaceXs
        bottomPadding: pane.theme.spaceXs
        leftPadding: pane.theme.spaceSm
        rightPadding: pane.theme.spaceSm

        contentItem: Item {
            implicitWidth: Math.min(Math.ceil(paneTipProbe.implicitWidth), 300)
            implicitHeight: paneTipLabel.implicitHeight

            Text {
                id: paneTipProbe
                visible: false
                text: tip.text
                font.family: pane.theme.fontSans
                font.pixelSize: pane.theme.tSmall
            }

            Text {
                id: paneTipLabel
                width: parent.width
                text: tip.text
                font.family: pane.theme.fontSans
                font.pixelSize: pane.theme.tSmall
                color: pane.theme.paper
                wrapMode: Text.Wrap
            }
        }

        background: Rectangle {
            color: pane.theme.surface
            border.width: 1
            border.color: pane.theme.line
            radius: pane.theme.rSm
        }
    }

    component PaneMenuItem: MenuItem {
        id: item
        implicitHeight: visible ? 32 : 0
        height: visible ? 32 : 0
        leftPadding: pane.theme.spaceMd
        rightPadding: pane.theme.spaceXl
        topPadding: 0
        bottomPadding: 0
        hoverEnabled: true

        contentItem: Text {
            text: item.text
            font.family: pane.theme.fontSans
            font.pixelSize: pane.theme.tSmall
            color: item.enabled ? pane.theme.paper : pane.theme.paperFaint
            verticalAlignment: Text.AlignVCenter
            horizontalAlignment: Text.AlignLeft
            elide: Text.ElideRight
        }

        background: Rectangle {
            radius: pane.theme.rSm
            color: (item.enabled && item.highlighted) ? pane.theme.aquaWash : "transparent"
        }
    }

    component PaneMenuSeparator: MenuSeparator {
        padding: 0
        topPadding: pane.theme.spaceXs
        bottomPadding: pane.theme.spaceXs
        leftPadding: pane.theme.spaceSm
        rightPadding: pane.theme.spaceSm
        implicitHeight: 1 + pane.theme.spaceXs * 2

        contentItem: Rectangle {
            implicitHeight: 1
            color: pane.theme.line
        }
    }

    component PaneMenu: Menu {
        padding: pane.theme.spaceXs

        background: Rectangle {
            implicitWidth: 196
            radius: pane.theme.rMd
            color: pane.theme.surface
            border.width: 1
            border.color: pane.theme.line
        }

        Overlay.modeless: Rectangle {
            color: "transparent"
        }
    }

    PaneMenu {
        id: sectionMenu

        PaneMenuItem {
            text: pane._t("ctx_open_folder", "Open Folder")
            onTriggered: backend.revealLocalPath(pane.folderPath)
        }
        PaneMenuItem {
            text: pane._t("btn_scan", "Scan")
            visible: pane.allowScan
            enabled: !pane.busy
            onTriggered: pane.actionScan()
        }
        PaneMenuSeparator {}
        PaneMenuItem {
            text: pane._t("ctx_clear_all", "Clear All…")
            enabled: !pane.busy && pane._rowCount > 0
            onTriggered: pane.actionClearAll()
        }
    }

    PaneMenu {
        id: rowMenu
        property string targetPath: ""
        property string targetName: ""
        property bool targetIsDir: false
        property int targetChildren: 0

        PaneMenuItem {
            text: rowMenu.targetIsDir
                ? pane._t("ctx_open_folder", "Open Folder")
                : pane._t("ctx_open", "Open")
            onTriggered: {
                if (rowMenu.targetIsDir) {
                    backend.revealLocalPath(rowMenu.targetPath);
                } else {
                    pane.actionOpenFile(rowMenu.targetPath, rowMenu.targetName);
                }
            }
        }
        PaneMenuItem {
            text: pane._t("ctx_reveal", "Open Containing Folder")
            visible: !rowMenu.targetIsDir
            onTriggered: backend.revealLocalPath(rowMenu.targetPath)
        }
        PaneMenuSeparator {}
        PaneMenuItem {
            text: pane._t("ctx_rename", "Rename…")
            enabled: !pane.busy
            onTriggered: pane.actionRename(rowMenu.targetPath, rowMenu.targetName)
        }
        PaneMenuItem {
            text: pane._t("ctx_move", "Move to…")
            visible: pane.allowMove
            enabled: !pane.busy && pane.allowMove
            onTriggered: pane.actionMove(rowMenu.targetPath, rowMenu.targetName)
        }
        PaneMenuSeparator {}
        PaneMenuItem {
            text: pane._t("ctx_delete", "Delete…")
            enabled: !pane.busy
            onTriggered: pane.actionDelete(
                rowMenu.targetPath,
                rowMenu.targetName,
                rowMenu.targetIsDir,
                rowMenu.targetChildren
            )
        }
    }

    Column {
        id: rootCol
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
        spacing: pane.theme.spaceXs

        Rectangle {
            id: sectionHead
            width: rootCol.width
            height: pane.theme.controlH
            radius: pane.theme.rSm
            color: headHover.hovered ? pane.theme.hover : "transparent"

            HoverHandler {
                id: headHover
            }

            MouseArea {
                id: headArea
                anchors.fill: parent
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: Qt.PointingHandCursor
                onClicked: function(mouse) {
                    if (mouse.button === Qt.RightButton) {
                        sectionMenu.popup(headArea, mouse.x, mouse.y);
                    } else {
                        pane.collapsed = !pane.collapsed;
                    }
                }
            }

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: pane.theme.spaceSm
                anchors.rightMargin: pane.theme.spaceXs
                spacing: pane.theme.spaceSm

                ChevronCanvas {
                    Layout.preferredWidth: 10
                    Layout.preferredHeight: 10
                    open: !pane.collapsed
                    strokeColor: pane.theme.paperFaint
                }

                Label {
                    text: pane.title.toUpperCase()
                    font.family: pane.theme.fontSans
                    font.pixelSize: pane.theme.tMicro
                    font.weight: Font.Bold
                    font.letterSpacing: 0.8
                    color: pane.theme.paperFaint
                }

                Label {
                    text: String(pane.countValue)
                    font.family: pane.theme.fontMono
                    font.pixelSize: pane.theme.tMicro
                    color: pane.theme.paperFaint
                }

                Item {
                    Layout.fillWidth: true
                }

                Rectangle {
                    id: scanBtn
                    visible: pane.allowScan
                    Layout.preferredWidth: 24
                    Layout.preferredHeight: 24
                    radius: pane.theme.rSm
                    color: pane.busy
                        ? "transparent"
                        : (scanArea.pressed
                            ? pane.theme.press
                            : (scanArea.containsMouse ? pane.theme.hover : "transparent"))

                    VectorGlyph {
                        anchors.centerIn: parent
                        width: Math.round(parent.width * 0.56)
                        height: Math.round(parent.height * 0.56)
                        kind: "refresh"
                        strokeWidth: 1.5
                        strokeColor: pane.busy
                            ? pane.theme.lineBright
                            : (scanArea.containsMouse ? pane.theme.paper : pane.theme.paperDim)
                    }

                    MouseArea {
                        id: scanArea
                        anchors.fill: parent
                        enabled: !pane.busy
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton
                        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                        onClicked: pane.actionScan()
                    }

                    PaneToolTip {
                        visible: scanArea.containsMouse
                        text: pane._t("btn_scan", "Scan")
                    }
                }

                Rectangle {
                    id: folderChip
                    Layout.preferredHeight: 24
                    Layout.preferredWidth: chipRow.implicitWidth + pane.theme.spaceSm * 2
                    radius: pane.theme.rSm
                    color: chipArea.pressed
                        ? pane.theme.press
                        : (chipArea.containsMouse ? pane.theme.aquaWash : pane.theme.hover)

                    Row {
                        id: chipRow
                        anchors.centerIn: parent
                        spacing: 5

                        VectorGlyph {
                            width: 12
                            height: 12
                            anchors.verticalCenter: parent.verticalCenter
                            kind: "folder"
                            strokeWidth: 1.3
                            strokeColor: (chipArea.pressed || chipArea.containsMouse)
                                ? pane.theme.aqua
                                : pane.theme.paperDim
                        }

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: pane.chipLabel
                            font.family: pane.theme.fontMono
                            font.pixelSize: pane.theme.tMicro
                            font.weight: Font.DemiBold
                            color: (chipArea.pressed || chipArea.containsMouse)
                                ? pane.theme.aqua
                                : pane.theme.paperDim
                        }
                    }

                    MouseArea {
                        id: chipArea
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton
                        cursorShape: Qt.PointingHandCursor
                        onClicked: backend.revealLocalPath(pane.folderPath)
                    }

                    PaneToolTip {
                        visible: chipArea.containsMouse && pane.folderPath.length > 0
                        text: pane.folderPath
                    }
                }
            }
        }

        Column {
            id: rowsCol
            width: rootCol.width
            spacing: 2
            visible: !pane.collapsed && pane._rowCount > 0

            Repeater {
                model: pane.rows || []

                delegate: Rectangle {
                    id: entryRow
                    required property var modelData
                    readonly property string tipText: pane._entryTooltip(modelData)

                    width: rowsCol.width
                    height: pane.theme.rowH
                    radius: pane.theme.rSm
                    color: rowArea.containsMouse ? pane.theme.hover : "transparent"

                    MouseArea {
                        id: rowArea
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        cursorShape: Qt.PointingHandCursor
                        onClicked: function(mouse) {
                            if (mouse.button === Qt.RightButton) {
                                rowMenu.targetPath = entryRow.modelData.path;
                                rowMenu.targetName = entryRow.modelData.name;
                                rowMenu.targetIsDir = Boolean(entryRow.modelData.isDir);
                                rowMenu.targetChildren = entryRow.modelData.childCount || 0;
                                rowMenu.popup(rowArea, mouse.x, mouse.y);
                            } else if (entryRow.modelData.isDir) {
                                backend.dispatch("toggleExpand", {
                                    side: pane.side,
                                    relPath: entryRow.modelData.relPath
                                });
                            } else {
                                pane.actionOpenFile(entryRow.modelData.path, entryRow.modelData.name);
                            }
                        }
                    }

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: pane.theme.spaceSm + (entryRow.modelData.depth || 0) * 20
                        anchors.rightMargin: pane.theme.spaceSm
                        spacing: pane.theme.spaceSm

                        ChevronCanvas {
                            visible: Boolean(entryRow.modelData.isDir)
                            Layout.preferredWidth: 10
                            Layout.preferredHeight: 10
                            open: Boolean(entryRow.modelData.expanded)
                            strokeColor: pane.theme.paperFaint
                        }

                        VectorGlyph {
                            Layout.preferredWidth: 14
                            Layout.preferredHeight: 14
                            kind: entryRow.modelData.isDir ? "folder" : "file"
                            strokeWidth: 1.3
                            strokeColor: entryRow.modelData.isDir
                                ? pane.theme.aqua
                                : pane.theme.paperFaint
                        }

                        Label {
                            text: entryRow.modelData.name || ""
                            font.family: pane.theme.fontSans
                            font.pixelSize: pane.theme.tSmall
                            color: pane.theme.paper
                            elide: Text.ElideMiddle
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                        }

                        Label {
                            visible: Boolean(entryRow.modelData.sizeText)
                            text: entryRow.modelData.sizeText || ""
                            font.family: pane.theme.fontMono
                            font.pixelSize: pane.theme.tMicro
                            color: pane.theme.paperFaint
                            horizontalAlignment: Text.AlignRight
                        }
                    }

                    PaneToolTip {
                        visible: rowArea.containsMouse && entryRow.tipText.length > 0
                        text: entryRow.tipText
                    }
                }
            }
        }
    }
}
