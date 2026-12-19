pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: win
    width: 1140
    height: 760
    minimumWidth: 940
    minimumHeight: 600
    visible: true
    title: "GeoFlow — " + (win.tr.app_subtitle || "KMZ Organizer & Autoformer")
    color: win.theme.ground

    // Single context-property bridge into Rust AppController.
    readonly property var api: backend
    readonly property var st: win.api ? (win.api.state || ({})) : ({})
    readonly property var tr: win.st.tr || ({})
    readonly property var inputRows: win.st.inputRows || []
    readonly property var outputRows: win.st.outputRows || []
    readonly property var idleRows: win.st.idleRows || []
    readonly property var stagesArr: win.st.stages || [true, true, true, true]
    readonly property var stepRows: win.st.steps || []
    readonly property var resultRows: win.st.results || []
    readonly property var resumeInfo: win.st.resumeBanner || ({})
    readonly property bool isBusy: Boolean(win.st.busy)
    readonly property string activeView: win.st.activeView || "idle"
    readonly property string appMode: win.st.appMode || "standardize"
    readonly property bool isValidateMode: win.appMode === "validate"
    readonly property string stdView: win.st.stdView || "idle"
    readonly property string valView: win.st.valView || "idle"
    readonly property var valStepRows: win.st.valSteps || []
    readonly property var valIdleRows: win.st.valIdleRows || []
    readonly property string validateSource: win.st.validateSource || "input"
    readonly property bool autoFixAll: Boolean(win.st.autoFixAll)
    readonly property var metadataPreview: win.st.metadataPreview || null
    readonly property int metadataCount: win.st.metadataCount || 0
    readonly property string metadataFileName: win.st.metadataFileName || ""
    readonly property int elapsedSec: win.st.elapsedSecs || 0
    readonly property int blockedCountVal: win.st.stageBlockedCount || 0
    readonly property Theme theme: appTheme

    property bool logExpanded: false
    property string lastLogPreview: ""
    property string toastText: ""
    property bool toastError: false
    property var pendingPrompt: ({})
    property bool showingStageBlocked: false

    Theme {
        id: appTheme
        mode: win.st.theme || "dark"
        resolvedFontSans: (win.api && win.api.fontSans) ? win.api.fontSans : "sans-serif"
        resolvedFontMono: (win.api && win.api.fontMono) ? win.api.fontMono : "monospace"
    }

    ListModel {
        id: logModel
    }

    onBlockedCountValChanged: {
        if (win.blockedCountVal > 0) {
            win.showingStageBlocked = true;
            stageBlockedTimer.restart();
        }
    }

    onStagesArrChanged: {
        win.showingStageBlocked = false;
    }

    Timer {
        id: stageBlockedTimer
        interval: 2400
        onTriggered: win.showingStageBlocked = false
    }

    Timer {
        id: toastTimer
        interval: 4500
        onTriggered: win.toastText = ""
    }

    function t(key, fallback) {
        return (win.tr && win.tr[key]) ? win.tr[key] : fallback;
    }

    function fmtElapsed(sec) {
        const m = Math.floor(sec / 60);
        const s = sec % 60;
        return (m < 10 ? "0" : "") + m + ":" + (s < 10 ? "0" : "") + s;
    }

    function reportSummaryText() {
        const tmpl = win.t("results_summary", "{projects} project(s) · {markers} markers · ");
        const raw = tmpl
            .replace("{projects}", win.st.totalProjects || 0)
            .replace("{markers}", win.st.totalMarkers || 0);
        return raw.replace(/[\s·]+$/, "");
    }

    function openAddFiles() {
        const paths = win.api.chooseOpenFiles(
            win.t("menu_browse_file", "Open KMZ/KML files…"),
            win.st.inputDir || "",
            "KMZ/KML files (*.kmz *.kml);;All files (*)"
        );
        if (paths && paths.length > 0) {
            win.api.dispatch("addFiles", { paths: paths });
        }
    }

    onMetadataPreviewChanged: {
        if (win.metadataPreview && win.metadataPreview.path) {
            metadataDialog.syncFromPreview(win.metadataPreview);
            if (!metadataDialog.opened) {
                metadataDialog.open();
            }
        } else if (metadataDialog.opened) {
            metadataDialog.close();
        }
    }

    function openMetadataFile() {
        const paths = win.api.chooseOpenFiles(
            win.t("meta_dialog_title", "Confirm Metadata Columns (PO & Vendor)"),
            win.st.workspaceDir || "",
            "Metadata files (*.xlsx *.csv);;Excel (*.xlsx);;CSV (*.csv);;All files (*)"
        );
        if (paths && paths.length > 0) {
            win.api.dispatch("inspectMetadata", { path: paths[0] });
        }
    }

    function requestFixAction(cmd, args, alreadyFixed) {
        if (alreadyFixed) {
            fixRepeatDialog.ask(cmd, args || ({}));
        } else {
            win.api.dispatch(cmd, args || ({}));
        }
    }

    function openAddFolder() {
        const dir = win.api.chooseExistingDir(
            win.t("menu_browse_dir", "Open folder…"),
            win.st.inputDir || ""
        );
        if (dir && dir.length > 0) {
            win.api.dispatch("addFiles", { paths: [dir] });
        }
    }

    function saveOutputAs() {
        const kmzCount = win.st.outputKmzCount || 0;
        if (kmzCount <= 0) {
            return;
        }
        const outDir = win.st.outputDir || "";
        const prefix = outDir ? (outDir + "/") : "";
        if (kmzCount <= 1) {
            const name = win.st.singleOutputKmzName || "output.kmz";
            const dest = win.api.chooseSaveFile(
                win.t("save_single_title", "Save project KMZ"),
                prefix + name,
                win.t("save_kmz_filter", "KMZ files (*.kmz)")
            );
            if (dest && dest.length > 0) {
                win.api.dispatch("exportOutput", { dest: dest });
            }
        } else {
            const zipName = win.t("zip_prefix", "GeoFlow_Output") + ".zip";
            const dest = win.api.chooseSaveFile(
                win.t("save_zip_title", "Save batch as ZIP"),
                prefix + zipName,
                win.t("save_zip_filter", "ZIP archives (*.zip)")
            );
            if (dest && dest.length > 0) {
                win.api.dispatch("exportOutput", { dest: dest });
            }
        }
    }

    function switchTheme(mode) {
        win.api.writeSetting("theme", mode);
        win.api.dispatch("setTheme", { theme: mode });
    }

    function toggleTheme() {
        win.switchTheme(win.theme.isLight ? "dark" : "light");
    }

    function switchLanguage(lang) {
        win.api.writeSetting("language", lang);
        win.api.dispatch("setLanguage", { language: lang });
    }

    Connections {
        target: win.api
        function onLogAppended(lines) {
            for (let i = 0; i < lines.length; i++) {
                logModel.append({ line: lines[i] });
                const trimmed = (lines[i] || "").trim();
                if (trimmed.length > 0) {
                    win.lastLogPreview = trimmed;
                }
            }
            if (win.logExpanded && logList.count > 0) {
                Qt.callLater(function() {
                    if (logList.count > 0) {
                        logList.positionViewAtEnd();
                    }
                });
            }
        }
        function onLogCleared() {
            logModel.clear();
            win.lastLogPreview = "";
        }
        function onToastRequested(message, isError) {
            win.toastText = message;
            win.toastError = isError;
            toastTimer.restart();
        }
        function onPromptRequested(prompt) {
            win.pendingPrompt = prompt;
            promptDialog.open();
        }
    }

    // ═════════════════════════════════════════ Inline Reusable Components ══

    component ThemedToolTip: ToolTip {
        id: tip
        delay: 500
        margins: 6
        topPadding: win.theme.spaceXs
        bottomPadding: win.theme.spaceXs
        leftPadding: win.theme.spaceSm
        rightPadding: win.theme.spaceSm

        contentItem: Item {
            implicitWidth: Math.min(Math.ceil(tipProbe.implicitWidth), 300)
            implicitHeight: tipLabel.implicitHeight

            Text {
                id: tipProbe
                visible: false
                text: tip.text
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tSmall
            }

            Text {
                id: tipLabel
                width: parent.width
                text: tip.text
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tSmall
                color: win.theme.paper
                wrapMode: Text.Wrap
            }
        }

        background: Rectangle {
            color: win.theme.surface
            border.width: 1
            border.color: win.theme.line
            radius: win.theme.rSm
        }
    }

    component ThemedMenu: Menu {
        padding: win.theme.spaceXs

        background: Rectangle {
            implicitWidth: 224
            radius: win.theme.rMd
            color: win.theme.surface
            border.width: 1
            border.color: win.theme.line
        }

        Overlay.modeless: Rectangle {
            color: "transparent"
        }
    }

    component ThemedMenuItem: MenuItem {
        id: mItem
        implicitHeight: visible ? 32 : 0
        height: visible ? 32 : 0
        leftPadding: mItem.checkable ? 30 : win.theme.spaceMd
        rightPadding: win.theme.spaceXl
        topPadding: 0
        bottomPadding: 0
        hoverEnabled: true

        indicator: Item {
            x: win.theme.spaceSm
            y: (mItem.height - height) / 2
            width: 14
            height: 14
            visible: mItem.checkable

            Canvas {
                anchors.fill: parent
                readonly property bool on: mItem.checked
                readonly property string tMode: win.theme.mode
                onOnChanged: requestPaint()
                onTModeChanged: requestPaint()
                onAvailableChanged: if (available) requestPaint()
                onPaint: {
                    const ctx = getContext("2d");
                    ctx.clearRect(0, 0, width, height);
                    if (!on) {
                        return;
                    }
                    ctx.strokeStyle = win.theme.aqua;
                    ctx.lineWidth = 1.9;
                    ctx.lineCap = "round";
                    ctx.lineJoin = "round";
                    ctx.beginPath();
                    ctx.moveTo(2.5, 7.2);
                    ctx.lineTo(5.8, 10.5);
                    ctx.lineTo(11.5, 4.0);
                    ctx.stroke();
                }
            }
        }

        contentItem: Text {
            text: mItem.text
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            color: mItem.enabled ? win.theme.paper : win.theme.paperFaint
            verticalAlignment: Text.AlignVCenter
            horizontalAlignment: Text.AlignLeft
            elide: Text.ElideRight
        }

        background: Rectangle {
            radius: win.theme.rSm
            color: (mItem.enabled && mItem.highlighted) ? win.theme.aquaWash : "transparent"
        }
    }

    component ThemedMenuSeparator: MenuSeparator {
        padding: 0
        topPadding: win.theme.spaceXs
        bottomPadding: win.theme.spaceXs
        leftPadding: win.theme.spaceSm
        rightPadding: win.theme.spaceSm
        implicitHeight: 1 + win.theme.spaceXs * 2

        contentItem: Rectangle {
            implicitHeight: 1
            color: win.theme.line
        }
    }

    component ThemedScrollBar: ScrollBar {
        id: sb
        policy: ScrollBar.AsNeeded
        visible: sb.size < 1.0
        implicitWidth: 8
        implicitHeight: 8
        padding: 2

        contentItem: Rectangle {
            implicitWidth: 4
            implicitHeight: 4
            radius: 2
            color: sb.pressed ? win.theme.paperFaint : win.theme.lineBright
            opacity: (sb.size >= 1.0) ? 0.0 : ((sb.hovered || sb.pressed || sb.active) ? 1.0 : 0.7)
        }

        background: Rectangle {
            color: "transparent"
        }
    }

    component BrandMark: Canvas {
        id: bm
        implicitWidth: 28
        implicitHeight: 28
        readonly property string tMode: win.theme.mode
        onTModeChanged: requestPaint()
        onWidthChanged: requestPaint()
        onHeightChanged: requestPaint()
        onAvailableChanged: if (available) requestPaint()

        onPaint: {
            const ctx = getContext("2d");
            ctx.clearRect(0, 0, width, height);
            const r = Math.min(win.theme.rMd, width * 0.28);

            ctx.fillStyle = win.theme.aquaWash;
            ctx.beginPath();
            ctx.moveTo(r, 0);
            ctx.lineTo(width - r, 0);
            ctx.quadraticCurveTo(width, 0, width, r);
            ctx.lineTo(width, height - r);
            ctx.quadraticCurveTo(width, height, width - r, height);
            ctx.lineTo(r, height);
            ctx.quadraticCurveTo(0, height, 0, height - r);
            ctx.lineTo(0, r);
            ctx.quadraticCurveTo(0, 0, r, 0);
            ctx.closePath();
            ctx.fill();

            const k = width / 40.0;
            const pts = [
                [9 * k, 28 * k],
                [14 * k, 17 * k],
                [20 * k, 27 * k],
                [26 * k, 16 * k],
                [31 * k, 27 * k]
            ];

            ctx.strokeStyle = win.theme.aqua;
            ctx.lineWidth = 1.6;
            ctx.lineCap = "round";
            ctx.lineJoin = "round";
            ctx.beginPath();
            ctx.moveTo(pts[0][0], pts[0][1]);
            for (let i = 1; i < pts.length; i++) {
                ctx.lineTo(pts[i][0], pts[i][1]);
            }
            ctx.stroke();

            const colors = [
                win.theme.strand1,
                win.theme.strand2,
                win.theme.strand3,
                win.theme.strand4,
                win.theme.aqua
            ];
            for (let j = 0; j < pts.length; j++) {
                ctx.fillStyle = colors[j];
                ctx.beginPath();
                ctx.arc(pts[j][0], pts[j][1], 3.2 * k, 0, Math.PI * 2);
                ctx.fill();
            }
        }
    }

    component SegmentedToggle: Rectangle {
        id: seg
        property var labels: []
        property var tips: []
        property int selectedIndex: 0
        property bool disabled: false
        property int pillHeight: 28
        signal indexSelected(int index)

        color: win.theme.sunk
        radius: win.theme.rMd
        implicitHeight: seg.pillHeight
        implicitWidth: segRow.implicitWidth + 6

        Row {
            id: segRow
            anchors.centerIn: parent
            spacing: 2

            Repeater {
                model: seg.labels

                delegate: Rectangle {
                    id: segBtn
                    required property string modelData
                    required property int index
                    readonly property bool selected: seg.selectedIndex === index
                    readonly property string tipText: (seg.tips && index < seg.tips.length) ? (seg.tips[index] || "") : ""

                    height: seg.pillHeight - 6
                    implicitWidth: segTxt.implicitWidth + 20
                    radius: win.theme.rSm
                    color: {
                        if (selected) {
                            return seg.disabled ? win.theme.line : win.theme.aqua;
                        }
                        if (!seg.disabled && segMouse.containsMouse) {
                            return win.theme.hover;
                        }
                        return "transparent";
                    }

                    Text {
                        id: segTxt
                        anchors.centerIn: parent
                        text: segBtn.modelData
                        font.family: win.theme.fontSans
                        font.pixelSize: win.theme.tSmall
                        font.weight: Font.DemiBold
                        color: {
                            if (segBtn.selected) {
                                return seg.disabled ? win.theme.paperFaint : win.theme.inkOnAqua;
                            }
                            if (seg.disabled) {
                                return win.theme.lineBright;
                            }
                            return segMouse.containsMouse ? win.theme.paper : win.theme.paperDim;
                        }
                    }

                    MouseArea {
                        id: segMouse
                        anchors.fill: parent
                        enabled: !seg.disabled
                        hoverEnabled: true
                        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                        onClicked: seg.indexSelected(segBtn.index)
                    }

                    ThemedToolTip {
                        visible: segMouse.containsMouse && segBtn.tipText.length > 0
                        text: segBtn.tipText
                    }
                }
            }
        }
    }

    component IconButton: Rectangle {
        id: ib
        property string glyph: "moon"
        property string tipText: ""
        property bool disabled: false
        signal clicked()

        implicitWidth: win.theme.iconBtn
        implicitHeight: win.theme.iconBtn
        radius: win.theme.rSm
        color: ib.disabled
            ? "transparent"
            : (ibMouse.pressed ? win.theme.press : (ibMouse.containsMouse ? win.theme.hover : "transparent"))

        Canvas {
            id: ibCanvas
            anchors.centerIn: parent
            width: Math.round(parent.width * 0.56)
            height: Math.round(parent.height * 0.56)
            readonly property string kind: ib.glyph
            readonly property string tMode: win.theme.mode
            readonly property color fg: ib.disabled
                ? win.theme.lineBright
                : (ibMouse.containsMouse ? win.theme.paper : win.theme.paperDim)

            onKindChanged: requestPaint()
            onTModeChanged: requestPaint()
            onFgChanged: requestPaint()
            onAvailableChanged: if (available) requestPaint()

            onPaint: {
                const ctx = getContext("2d");
                ctx.clearRect(0, 0, width, height);
                const s = Math.min(width, height) / 16.0;
                const ox = width / 2.0 - 8.0 * s;
                const oy = height / 2.0 - 8.0 * s;
                function px(x) { return ox + x * s; }
                function py(y) { return oy + y * s; }

                ctx.strokeStyle = fg;
                ctx.lineWidth = 1.5;
                ctx.lineCap = "round";
                ctx.lineJoin = "round";

                if (kind === "sun") {
                    ctx.beginPath();
                    ctx.arc(px(8), py(8), 2.8 * s, 0, Math.PI * 2);
                    ctx.stroke();
                    for (let i = 0; i < 8; i++) {
                        const a = Math.PI * i / 4.0;
                        ctx.beginPath();
                        ctx.moveTo(px(8 + 5.0 * Math.cos(a)), py(8 + 5.0 * Math.sin(a)));
                        ctx.lineTo(px(8 + 6.6 * Math.cos(a)), py(8 + 6.6 * Math.sin(a)));
                        ctx.stroke();
                    }
                } else {
                    // Geometric crescent matching outer(8,8,5.6) minus bite(11,5.4,4.6).
                    const x1 = 8.0, y1 = 8.0, r1 = 5.6;
                    const x2 = 11.0, y2 = 5.4, r2 = 4.6;
                    const dx = x2 - x1;
                    const dy = y2 - y1;
                    const d = Math.hypot(dx, dy);
                    const a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
                    const h = Math.sqrt(Math.max(0.0, r1 * r1 - a * a));
                    const mx = x1 + (a * dx) / d;
                    const my = y1 + (a * dy) / d;
                    const ix1 = mx + (h * -dy) / d;
                    const iy1 = my + (h * dx) / d;
                    const ix2 = mx - (h * -dy) / d;
                    const iy2 = my - (h * dx) / d;

                    const ang1A = Math.atan2(iy1 - y1, ix1 - x1);
                    const ang1B = Math.atan2(iy2 - y1, ix2 - x1);
                    const ang2B = Math.atan2(iy2 - y2, ix2 - x2);
                    const ang2A = Math.atan2(iy1 - y2, ix1 - x2);

                    ctx.beginPath();
                    ctx.arc(px(x1), py(y1), r1 * s, ang1A, ang1B, false);
                    ctx.arc(px(x2), py(y2), r2 * s, ang2B, ang2A, true);
                    ctx.closePath();
                    ctx.stroke();
                }
            }
        }

        MouseArea {
            id: ibMouse
            anchors.fill: parent
            enabled: !ib.disabled
            hoverEnabled: true
            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: ib.clicked()
        }

        ThemedToolTip {
            visible: ibMouse.containsMouse && ib.tipText.length > 0
            text: ib.tipText
        }
    }

    component PickerButton: Rectangle {
        id: pb
        property string glyph: "file"
        property string label: ""
        property bool disabled: false
        signal clicked()

        implicitHeight: 34
        radius: win.theme.rMd
        color: pb.disabled
            ? win.theme.sunk
            : (pbMouse.pressed ? win.theme.press : (pbMouse.containsMouse ? win.theme.aquaWash : win.theme.surface))

        Row {
            anchors.centerIn: parent
            spacing: win.theme.spaceSm

            Canvas {
                id: pbCanvas
                width: 14
                height: 14
                anchors.verticalCenter: parent.verticalCenter
                readonly property string kind: pb.glyph
                readonly property string tMode: win.theme.mode
                readonly property color fg: pb.disabled
                    ? win.theme.lineBright
                    : ((pbMouse.containsMouse || pbMouse.pressed) ? win.theme.aqua : win.theme.paperDim)

                onKindChanged: requestPaint()
                onTModeChanged: requestPaint()
                onFgChanged: requestPaint()
                onAvailableChanged: if (available) requestPaint()

                onPaint: {
                    const ctx = getContext("2d");
                    ctx.clearRect(0, 0, width, height);
                    const s = Math.min(width, height) / 16.0;
                    const ox = width / 2.0 - 8.0 * s;
                    const oy = height / 2.0 - 8.0 * s;
                    function px(x) { return ox + x * s; }
                    function py(y) { return oy + y * s; }

                    ctx.strokeStyle = fg;
                    ctx.lineWidth = 1.4;
                    ctx.lineCap = "round";
                    ctx.lineJoin = "round";

                    if (kind === "folder") {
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
                    } else {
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

            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: pb.label
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tSmall
                font.weight: Font.DemiBold
                color: pb.disabled
                    ? win.theme.paperFaint
                    : ((pbMouse.containsMouse || pbMouse.pressed) ? win.theme.aqua : win.theme.paper)
            }
        }

        MouseArea {
            id: pbMouse
            anchors.fill: parent
            enabled: !pb.disabled
            hoverEnabled: true
            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: pb.clicked()
        }
    }

    component DropZone: Item {
        id: dz
        property bool compact: false
        property bool externalDrag: false
        property bool disabled: false
        readonly property bool dragActive: dropArea.containsDrag || dz.externalDrag
        signal clicked()
        signal droppedUrls(var urls)

        implicitHeight: dz.compact ? 52 : 112

        Behavior on implicitHeight {
            NumberAnimation {
                duration: 140
                easing.type: Easing.OutCubic
            }
        }

        Canvas {
            id: dzCanvas
            anchors.fill: parent
            readonly property bool isCompact: dz.compact
            readonly property bool isActive: dz.dragActive
            readonly property bool isHover: dzHover.hovered && !dz.disabled
            readonly property string tMode: win.theme.mode

            onIsCompactChanged: requestPaint()
            onIsActiveChanged: requestPaint()
            onIsHoverChanged: requestPaint()
            onTModeChanged: requestPaint()
            onWidthChanged: requestPaint()
            onHeightChanged: requestPaint()
            onAvailableChanged: if (available) requestPaint()

            onPaint: {
                const ctx = getContext("2d");
                ctx.clearRect(0, 0, width, height);
                if (width <= 4 || height <= 4) {
                    return;
                }

                const x = 1, y = 1, w = width - 2, h = height - 2;
                const r = win.theme.rLg;
                ctx.beginPath();
                ctx.moveTo(x + r, y);
                ctx.lineTo(x + w - r, y);
                ctx.quadraticCurveTo(x + w, y, x + w, y + r);
                ctx.lineTo(x + w, y + h - r);
                ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
                ctx.lineTo(x + r, y + h);
                ctx.quadraticCurveTo(x, y + h, x, y + h - r);
                ctx.lineTo(x, y + r);
                ctx.quadraticCurveTo(x, y, x + r, y);
                ctx.closePath();

                ctx.fillStyle = isActive
                    ? win.theme.aquaWash
                    : (isHover ? win.theme.hover : win.theme.sunk);
                ctx.fill();

                ctx.save();
                ctx.setLineDash([5, 4]);
                ctx.strokeStyle = isActive ? win.theme.aqua : win.theme.lineBright;
                ctx.lineWidth = isActive ? 1.6 : 1.2;
                ctx.stroke();
                ctx.restore();

                const side = isCompact ? 22.0 : 30.0;
                const cx = isCompact ? (x + 26.0) : (x + w / 2.0);
                const cy = isCompact ? (y + h / 2.0) : (y + 32.0);
                const s = side / 16.0;
                const ox = cx - 8.0 * s;
                const oy = cy - 8.0 * s;
                function px(gx) { return ox + gx * s; }
                function py(gy) { return oy + gy * s; }

                ctx.strokeStyle = win.theme.aqua;
                ctx.lineWidth = 1.6;
                ctx.lineCap = "round";
                ctx.lineJoin = "round";

                ctx.beginPath();
                ctx.moveTo(px(8), py(1.5));
                ctx.lineTo(px(8), py(9));
                ctx.stroke();

                ctx.beginPath();
                ctx.moveTo(px(5), py(6.5));
                ctx.lineTo(px(8), py(9.5));
                ctx.lineTo(px(11), py(6.5));
                ctx.stroke();

                ctx.beginPath();
                ctx.moveTo(px(2), py(9));
                ctx.lineTo(px(2), py(14));
                ctx.lineTo(px(14), py(14));
                ctx.lineTo(px(14), py(9));
                ctx.stroke();
            }
        }

        Text {
            id: dzText
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: dz.compact ? 52 : win.theme.spaceLg
            anchors.rightMargin: win.theme.spaceLg
            y: dz.compact ? Math.round((parent.height - implicitHeight) / 2) : 60
            height: implicitHeight
            horizontalAlignment: dz.compact ? Text.AlignLeft : Text.AlignHCenter
            elide: Text.ElideRight
            text: dz.dragActive
                ? win.t("drop_title_active", "Release to add files")
                : win.t("drop_title", "Drag and drop here")
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            font.weight: Font.DemiBold
            color: dz.dragActive ? win.theme.aqua : win.theme.paperDim
        }

        HoverHandler {
            id: dzHover
        }

        MouseArea {
            anchors.fill: parent
            enabled: !dz.disabled
            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: dz.clicked()
        }

        DropArea {
            id: dropArea
            anchors.fill: parent
            enabled: !dz.disabled
            onEntered: function(drag) {
                if (!drag.hasUrls) {
                    drag.accepted = false;
                }
            }
            onDropped: function(drop) {
                if (!dz.disabled && drop.hasUrls) {
                    dz.droppedUrls(drop.urls);
                }
            }
        }

        ThemedToolTip {
            visible: dzHover.hovered && !dz.dragActive && win.t("drop_hint", "").length > 0
            text: win.t("drop_hint", "")
        }
    }

    component ToggleSwitch: Item {
        id: sw
        property string text: ""
        property string tipText: ""
        property bool checked: false
        property bool disabled: false
        signal toggled(bool value)

        readonly property int trackW: 34
        readonly property int trackH: 18
        readonly property int inset: 3

        property real animPos: checked ? 1.0 : 0.0
        Behavior on animPos {
            NumberAnimation {
                duration: 150
                easing.type: Easing.OutCubic
            }
        }

        implicitHeight: win.theme.controlH
        implicitWidth: sw.trackW + win.theme.spaceSm + swLabel.implicitWidth + win.theme.spaceMd * 2

        Rectangle {
            anchors.fill: parent
            anchors.margins: 1
            radius: win.theme.rMd
            color: (!sw.disabled && swMouse.containsMouse) ? win.theme.hover : "transparent"
        }

        Rectangle {
            id: swTrack
            x: 1 + win.theme.spaceSm
            anchors.verticalCenter: parent.verticalCenter
            width: sw.trackW
            height: sw.trackH
            radius: sw.trackH / 2.0
            color: win.theme.mixColor(win.theme.switchOff, win.theme.aqua, sw.animPos)
            opacity: sw.disabled ? 0.43 : 1.0

            Rectangle {
                readonly property real d: sw.trackH - 2 * sw.inset
                width: d
                height: d
                radius: d / 2.0
                y: sw.inset
                x: sw.inset + (sw.trackW - 2 * sw.inset - d) * sw.animPos
                color: win.theme.mixColor(win.theme.knobOff, win.theme.knobOn, sw.animPos)
                opacity: sw.disabled ? 0.6 : 1.0
            }
        }

        Text {
            id: swLabel
            x: swTrack.x + swTrack.width + win.theme.spaceSm
            anchors.verticalCenter: parent.verticalCenter
            text: sw.text
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            color: sw.disabled
                ? win.theme.paperFaint
                : win.theme.mixColor(win.theme.paperDim, win.theme.paper, sw.animPos)
        }

        MouseArea {
            id: swMouse
            anchors.fill: parent
            enabled: !sw.disabled
            hoverEnabled: true
            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: sw.toggled(!sw.checked)
        }

        ThemedToolTip {
            visible: swMouse.containsMouse && sw.tipText.length > 0
            text: sw.tipText
        }
    }

    component StageTrack: Item {
        id: stTrack
        property var stages: [true, true, true, true]
        property var labels: ["Split", "Level", "Folder", "Icons"]
        property var tips: ["", "", "", ""]
        property bool running: false
        property bool runSuccess: false
        property int currentStage: 0
        property real fraction: 0.0
        property bool indeterminate: false
        property int blockedCount: 0
        property int blockedStage: 0
        signal stageToggled(int stage)

        readonly property int pad: 44
        readonly property real nodeR: 13
        readonly property real lineY: 22
        readonly property real labelY: 44
        readonly property real hitR: 26

        property int hoverStage: 0
        property real phase: 0.0
        property real nudgeT: 1.0
        property real animFrac: fraction

        Behavior on animFrac {
            enabled: stTrack.running || stTrack.runSuccess
            NumberAnimation {
                duration: 240
                easing.type: Easing.OutCubic
            }
        }

        onBlockedCountChanged: {
            if (blockedCount > 0) {
                nudgeAnim.restart();
            }
        }

        NumberAnimation {
            id: nudgeAnim
            target: stTrack
            property: "nudgeT"
            from: 0.0
            to: 1.0
            duration: 360
            easing.type: Easing.Linear
        }

        Timer {
            running: stTrack.running && (stTrack.indeterminate || stTrack.currentStage >= 1)
            interval: 33
            repeat: true
            onTriggered: {
                stTrack.phase = (stTrack.phase + 0.016) % 1.0;
                trackCanvas.requestPaint();
            }
        }

        function nodeX(index) {
            const x0 = stTrack.pad;
            const x1 = Math.max(stTrack.width - stTrack.pad, x0 + 1);
            return x0 + (x1 - x0) * index / 3.0;
        }

        function stageAt(mx, my) {
            if (my < -4 || my > stTrack.height) {
                return 0;
            }
            for (let i = 0; i < 4; i++) {
                if (Math.abs(mx - stTrack.nodeX(i)) <= stTrack.hitR) {
                    return i + 1;
                }
            }
            return 0;
        }

        implicitHeight: 68

        Canvas {
            id: trackCanvas
            anchors.fill: parent
            readonly property string tMode: win.theme.mode
            readonly property var stg: stTrack.stages
            readonly property var lbls: stTrack.labels
            readonly property bool isRun: stTrack.running
            readonly property bool isDone: stTrack.runSuccess
            readonly property int curStg: stTrack.currentStage
            readonly property real curFrac: stTrack.animFrac
            readonly property bool isIndet: stTrack.indeterminate
            readonly property int hovStg: stTrack.hoverStage
            readonly property real curNudge: stTrack.nudgeT

            onTModeChanged: requestPaint()
            onStgChanged: requestPaint()
            onLblsChanged: requestPaint()
            onIsRunChanged: requestPaint()
            onIsDoneChanged: requestPaint()
            onCurStgChanged: requestPaint()
            onCurFracChanged: requestPaint()
            onIsIndetChanged: requestPaint()
            onHovStgChanged: requestPaint()
            onCurNudgeChanged: requestPaint()
            onWidthChanged: requestPaint()
            onHeightChanged: requestPaint()
            onAvailableChanged: if (available) requestPaint()

            onPaint: {
                const ctx = getContext("2d");
                ctx.clearRect(0, 0, width, height);
                if (width <= stTrack.pad * 2) {
                    return;
                }

                const x0 = stTrack.nodeX(0);
                const x1 = stTrack.nodeX(3);
                const y = stTrack.lineY;

                ctx.lineCap = "round";
                ctx.lineJoin = "round";
                ctx.setLineDash([]);

                // Base trunk line
                ctx.strokeStyle = win.theme.switchOff;
                ctx.lineWidth = 2;
                ctx.beginPath();
                ctx.moveTo(x0, y);
                ctx.lineTo(x1, y);
                ctx.stroke();

                // Progress / pulse trunk fill
                if (isRun && isIndet) {
                    const pulseW = 120.0;
                    const span = (x1 - x0) + pulseW;
                    const head = x0 - pulseW / 2.0 + span * stTrack.phase;
                    const steps = 14;
                    for (let k = 0; k < steps; k++) {
                        const kt = k / (steps - 1);
                        const segA = head - pulseW / 2.0 + pulseW * kt;
                        const segB = segA + pulseW / steps + 1.0;
                        if (segB < x0 || segA > x1) {
                            continue;
                        }
                        const alpha = 0.88 * Math.pow(Math.sin(Math.PI * kt), 2);
                        ctx.strokeStyle = win.theme.withAlpha(win.theme.aqua, alpha);
                        ctx.lineWidth = 2;
                        ctx.beginPath();
                        ctx.moveTo(Math.max(segA, x0), y);
                        ctx.lineTo(Math.min(segB, x1), y);
                        ctx.stroke();
                    }
                } else {
                    const fillFrac = isDone ? 1.0 : (isRun ? Math.min(Math.max(curFrac, 0.0), 1.0) : 0.0);
                    if (fillFrac > 0) {
                        ctx.strokeStyle = win.theme.aqua;
                        ctx.lineWidth = 2;
                        ctx.beginPath();
                        ctx.moveTo(x0, y);
                        ctx.lineTo(x0 + (x1 - x0) * fillFrac, y);
                        ctx.stroke();
                    }
                }

                for (let i = 0; i < 4; i++) {
                    const s = i + 1;
                    let x = stTrack.nodeX(i);
                    if (s === stTrack.blockedStage && curNudge < 1.0) {
                        x += Math.sin(curNudge * Math.PI * 6.0) * (1.0 - curNudge) * 5.0;
                    }

                    const strand = win.theme.strandColor(s);
                    const on = Boolean(stg && stg[i]);
                    const done = on && ((isRun && curStg > s) || isDone);
                    const active = isRun && curStg === s;
                    const pending = isRun && on && !done && !active;
                    const hovered = !isRun && hovStg === s;
                    const r = stTrack.nodeR + (hovered ? 1.5 : 0.0);

                    if (hovered) {
                        ctx.fillStyle = win.theme.hover;
                        ctx.beginPath();
                        ctx.arc(x, y, r + 7, 0, Math.PI * 2);
                        ctx.fill();
                    }

                    if (active) {
                        const haloAlpha = 0.16 + 0.20 * Math.pow(Math.sin(Math.PI * stTrack.phase), 2);
                        ctx.fillStyle = win.theme.withAlpha(strand, haloAlpha);
                        ctx.beginPath();
                        ctx.arc(x, y, r + 8, 0, Math.PI * 2);
                        ctx.fill();
                    }

                    let ink = win.theme.inkOnStrand;
                    ctx.save();
                    if (pending) {
                        ctx.fillStyle = win.theme.surface;
                        ctx.strokeStyle = strand;
                        ctx.lineWidth = 2;
                        ctx.setLineDash([]);
                        ctx.beginPath();
                        ctx.arc(x, y, r - 1, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.stroke();
                        ink = win.theme.paperDim;
                    } else if (on) {
                        ctx.fillStyle = strand;
                        ctx.strokeStyle = strand;
                        ctx.lineWidth = 1.5;
                        ctx.setLineDash([]);
                        ctx.beginPath();
                        ctx.arc(x, y, r - 0.75, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.stroke();
                        ink = win.theme.inkOnStrand;
                    } else {
                        ctx.fillStyle = win.theme.surface;
                        ctx.strokeStyle = win.theme.lineBright;
                        ctx.lineWidth = 1.5;
                        ctx.setLineDash([2, 2]);
                        ctx.beginPath();
                        ctx.arc(x, y, r - 0.75, 0, Math.PI * 2);
                        ctx.fill();
                        ctx.stroke();
                        ink = win.theme.paperFaint;
                    }
                    ctx.restore();

                    if (done) {
                        ctx.strokeStyle = win.theme.inkOnStrand;
                        ctx.lineWidth = 2.0;
                        ctx.beginPath();
                        ctx.moveTo(x - 4.6, y + 0.4);
                        ctx.lineTo(x - 1.4, y + 3.8);
                        ctx.lineTo(x + 4.8, y - 3.4);
                        ctx.stroke();
                    } else {
                        ctx.fillStyle = ink;
                        ctx.font = "700 " + win.theme.tSmall + "px \"" + win.theme.fontSans + "\"";
                        ctx.textAlign = "center";
                        ctx.textBaseline = "middle";
                        ctx.fillText(String(s), x, y + 0.5);
                    }

                    const lbl = (lbls && lbls[i]) ? lbls[i] : String(s);
                    ctx.fillStyle = on ? win.theme.paper : win.theme.paperFaint;
                    ctx.font = (on ? "700 " : "400 ") + win.theme.tSmall + "px \"" + win.theme.fontSans + "\"";
                    ctx.textAlign = "center";
                    ctx.textBaseline = "top";
                    ctx.fillText(lbl, x, stTrack.labelY);
                }
            }
        }

        MouseArea {
            id: trackMouse
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton
            cursorShape: (!stTrack.running && stTrack.hoverStage > 0) ? Qt.PointingHandCursor : Qt.ArrowCursor

            onPositionChanged: function(mouse) {
                const s = !stTrack.running ? stTrack.stageAt(mouse.x, mouse.y) : 0;
                if (s !== stTrack.hoverStage) {
                    stTrack.hoverStage = s;
                }
            }
            onExited: stTrack.hoverStage = 0
            onClicked: function(mouse) {
                if (stTrack.running) {
                    return;
                }
                const s = stTrack.stageAt(mouse.x, mouse.y);
                if (s > 0) {
                    stTrack.stageToggled(s);
                }
            }
        }

        ThemedToolTip {
            visible: stTrack.hoverStage > 0 && !stTrack.running && (stTrack.tips[stTrack.hoverStage - 1] || "").length > 0
            text: stTrack.hoverStage > 0 ? (stTrack.tips[stTrack.hoverStage - 1] || "") : ""
            x: stTrack.hoverStage > 0 ? Math.max(0, Math.min(stTrack.width - width, stTrack.nodeX(stTrack.hoverStage - 1) - width / 2)) : 0
            y: -height - 4
        }
    }

    component ActionButton: Rectangle {
        id: ab
        property bool busy: false
        property bool stopping: false
        property string runText: "Run"
        property string stopText: "Stop"
        property string stoppingText: "Stopping…"
        signal clicked()

        readonly property bool interactable: !ab.busy || !ab.stopping
        implicitWidth: win.theme.actionW
        implicitHeight: win.theme.actionH
        radius: win.theme.rMd
        color: {
            if (!ab.busy) {
                if (abMouse.pressed) return win.theme.aquaPress;
                if (abMouse.containsMouse) return win.theme.aquaHover;
                return win.theme.aqua;
            }
            if (ab.stopping) {
                return win.theme.failWash;
            }
            return (abMouse.containsMouse || abMouse.pressed) ? win.theme.fail : win.theme.failWash;
        }

        Text {
            anchors.centerIn: parent
            text: !ab.busy ? ab.runText : (ab.stopping ? ab.stoppingText : ab.stopText)
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tMed
            font.weight: Font.Bold
            color: {
                if (!ab.busy) {
                    return win.theme.inkOnAqua;
                }
                if (ab.stopping) {
                    return win.theme.paperFaint;
                }
                return (abMouse.containsMouse || abMouse.pressed) ? win.theme.ground : win.theme.fail;
            }
        }

        MouseArea {
            id: abMouse
            anchors.fill: parent
            enabled: ab.interactable
            hoverEnabled: true
            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: ab.clicked()
        }
    }

    component SoftButton: Rectangle {
        id: sBtn
        property string text: ""
        property bool disabled: false
        signal clicked()

        implicitHeight: 30
        implicitWidth: sTxt.implicitWidth + win.theme.spaceMd * 2
        radius: win.theme.rSm
        color: sBtn.disabled
            ? "transparent"
            : (sMouse.pressed ? win.theme.aquaPress : (sMouse.containsMouse ? win.theme.aqua : win.theme.aquaWash))

        Text {
            id: sTxt
            anchors.centerIn: parent
            text: sBtn.text
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tSmall
            font.weight: Font.DemiBold
            color: sBtn.disabled
                ? win.theme.lineBright
                : ((sMouse.containsMouse || sMouse.pressed) ? win.theme.inkOnAqua : win.theme.aqua)
        }

        MouseArea {
            id: sMouse
            anchors.fill: parent
            enabled: !sBtn.disabled
            hoverEnabled: true
            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: sBtn.clicked()
        }
    }

    component GhostButton: Rectangle {
        id: gBtn
        property string text: ""
        property bool disabled: false
        property bool active: false
        signal clicked()

        implicitHeight: 28
        implicitWidth: gTxt.implicitWidth + win.theme.spaceMd * 2
        radius: win.theme.rSm
        color: gBtn.disabled
            ? "transparent"
            : (gBtn.active ? win.theme.hover : (gMouse.pressed ? win.theme.press : (gMouse.containsMouse ? win.theme.hover : "transparent")))

        Text {
            id: gTxt
            anchors.centerIn: parent
            text: gBtn.text
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tSmall
            font.weight: Font.DemiBold
            color: gBtn.disabled
                ? win.theme.lineBright
                : ((gBtn.active || gMouse.containsMouse) ? win.theme.paper : win.theme.paperDim)
        }

        MouseArea {
            id: gMouse
            anchors.fill: parent
            enabled: !gBtn.disabled
            hoverEnabled: true
            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: gBtn.clicked()
        }
    }

    component LiveProgressBar: Canvas {
        id: lpb
        property bool indeterminate: false
        property real fraction: 0.0
        property real phase: 0.0
        property real animFrac: fraction
        readonly property string tMode: win.theme.mode

        Behavior on animFrac {
            enabled: lpb.visible && !lpb.indeterminate
            NumberAnimation {
                duration: 220
                easing.type: Easing.OutCubic
            }
        }

        implicitHeight: win.theme.spaceXs
        onTModeChanged: requestPaint()
        onIndeterminateChanged: requestPaint()
        onAnimFracChanged: requestPaint()
        onWidthChanged: requestPaint()
        onAvailableChanged: if (available) requestPaint()

        Timer {
            running: lpb.visible && lpb.indeterminate
            interval: 33
            repeat: true
            onTriggered: {
                lpb.phase = (lpb.phase + 0.018) % 1.0;
                lpb.requestPaint();
            }
        }

        onPaint: {
            const ctx = getContext("2d");
            ctx.clearRect(0, 0, width, height);
            if (width <= 0 || height <= 0) {
                return;
            }

            function fillPill(x, y, w, h, fillCol) {
                const r = Math.min(2.0, w / 2.0, h / 2.0);
                ctx.fillStyle = fillCol;
                ctx.beginPath();
                ctx.moveTo(x + r, y);
                ctx.lineTo(x + w - r, y);
                ctx.quadraticCurveTo(x + w, y, x + w, y + r);
                ctx.lineTo(x + w, y + h - r);
                ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
                ctx.lineTo(x + r, y + h);
                ctx.quadraticCurveTo(x, y + h, x, y + h - r);
                ctx.lineTo(x, y + r);
                ctx.quadraticCurveTo(x, y, x + r, y);
                ctx.closePath();
                ctx.fill();
            }

            fillPill(0, 0, width, height, win.theme.sunk);

            if (indeterminate) {
                const barW = Math.max(48.0, width * 0.28);
                const span = width + barW;
                const rawX = -barW + span * phase;
                const x1 = Math.min(width, rawX + barW);
                const x0 = Math.max(0.0, rawX);
                if (x1 > x0) {
                    fillPill(x0, 0, x1 - x0, height, win.theme.aqua);
                }
            } else if (animFrac > 0) {
                const fw = Math.max(4.0, Math.min(width, width * animFrac));
                fillPill(0, 0, fw, height, win.theme.aqua);
            }
        }
    }

    component PhaseStepRow: Rectangle {
        id: psr
        property string title: ""
        property string detail: ""
        property string rawStatus: "pending"
        readonly property string normState: {
            if (psr.rawStatus === "running" || psr.rawStatus === "active") return "active";
            if (psr.rawStatus === "done") return "done";
            if (psr.rawStatus === "off" || psr.rawStatus === "direct" || psr.rawStatus === "skipped") return "skipped";
            return "pending";
        }

        implicitHeight: win.theme.controlH
        radius: win.theme.rSm
        color: psr.normState === "active" ? win.theme.sunk : "transparent"

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: win.theme.spaceMd
            anchors.rightMargin: win.theme.spaceMd
            spacing: win.theme.spaceMd

            Canvas {
                id: psrCanvas
                Layout.preferredWidth: 18
                Layout.preferredHeight: 18
                readonly property string stateKey: psr.normState
                readonly property string tMode: win.theme.mode

                onStateKeyChanged: requestPaint()
                onTModeChanged: requestPaint()
                onAvailableChanged: if (available) requestPaint()

                onPaint: {
                    const ctx = getContext("2d");
                    ctx.clearRect(0, 0, width, height);
                    const cx = width / 2.0;
                    const cy = height / 2.0;
                    const rad = 6.5;

                    ctx.lineCap = "round";
                    ctx.lineJoin = "round";

                    if (stateKey === "active") {
                        ctx.fillStyle = win.theme.aquaWash;
                        ctx.beginPath();
                        ctx.arc(cx, cy, rad + 2.5, 0, Math.PI * 2);
                        ctx.fill();

                        ctx.fillStyle = win.theme.aqua;
                        ctx.beginPath();
                        ctx.arc(cx, cy, 4.5, 0, Math.PI * 2);
                        ctx.fill();
                    } else if (stateKey === "done") {
                        ctx.fillStyle = win.theme.ok;
                        ctx.beginPath();
                        ctx.arc(cx, cy, rad, 0, Math.PI * 2);
                        ctx.fill();

                        ctx.strokeStyle = win.theme.inkOnAqua;
                        ctx.lineWidth = 1.7;
                        ctx.beginPath();
                        ctx.moveTo(cx - 3.0, cy + 0.2);
                        ctx.lineTo(cx - 0.8, cy + 2.4);
                        ctx.lineTo(cx + 3.2, cy - 2.2);
                        ctx.stroke();
                    } else if (stateKey === "skipped") {
                        ctx.strokeStyle = win.theme.lineBright;
                        ctx.lineWidth = 1.4;
                        ctx.beginPath();
                        ctx.arc(cx, cy, rad - 0.5, 0, Math.PI * 2);
                        ctx.stroke();

                        ctx.strokeStyle = win.theme.paperFaint;
                        ctx.lineWidth = 1.5;
                        ctx.beginPath();
                        ctx.moveTo(cx - 2.6, cy);
                        ctx.lineTo(cx + 2.6, cy);
                        ctx.stroke();
                    } else {
                        ctx.strokeStyle = win.theme.lineBright;
                        ctx.lineWidth = 1.5;
                        ctx.beginPath();
                        ctx.arc(cx, cy, rad - 0.5, 0, Math.PI * 2);
                        ctx.stroke();
                    }
                }
            }

            Text {
                text: psr.title
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tBase
                font.weight: psr.normState === "active" ? Font.DemiBold : Font.Medium
                color: psr.normState === "active"
                    ? win.theme.paper
                    : (psr.normState === "done" ? win.theme.paperDim : win.theme.paperFaint)
                elide: Text.ElideRight
                Layout.fillWidth: true
                Layout.minimumWidth: 0
            }

            Text {
                text: psr.detail
                font.family: win.theme.fontMono
                font.pixelSize: win.theme.tMicro
                color: psr.normState === "active" ? win.theme.aqua : win.theme.paperFaint
                horizontalAlignment: Text.AlignRight
            }
        }
    }

    component LogChevron: Canvas {
        id: lChev
        property bool open: false
        readonly property string tMode: win.theme.mode

        implicitWidth: 10
        implicitHeight: 10
        rotation: lChev.open ? 90 : 0

        Behavior on rotation {
            NumberAnimation {
                duration: 140
                easing.type: Easing.OutCubic
            }
        }

        onTModeChanged: requestPaint()
        onAvailableChanged: if (available) requestPaint()

        onPaint: {
            const ctx = getContext("2d");
            ctx.clearRect(0, 0, width, height);
            const cx = width / 2.0;
            const cy = height / 2.0;
            const r = width * 0.22;
            ctx.strokeStyle = win.theme.paperFaint;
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

    component ThemedDialog: Dialog {
        id: tDlg
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        padding: win.theme.spaceLg
        topPadding: win.theme.spaceSm
        bottomPadding: win.theme.spaceLg

        Overlay.modal: Rectangle {
            color: win.theme.isLight
                ? Qt.rgba(20 / 255, 32 / 255, 42 / 255, 0.28)
                : Qt.rgba(4 / 255, 12 / 255, 16 / 255, 0.58)
        }

        background: Rectangle {
            color: win.theme.surface
            radius: win.theme.rLg
            border.width: 1
            border.color: win.theme.line
        }

        header: Item {
            implicitHeight: 46

            Text {
                anchors.left: parent.left
                anchors.leftMargin: win.theme.spaceLg
                anchors.right: parent.right
                anchors.rightMargin: win.theme.spaceLg
                anchors.verticalCenter: parent.verticalCenter
                text: tDlg.title
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tMed
                font.weight: Font.DemiBold
                color: win.theme.paper
                elide: Text.ElideRight
            }
        }
    }

    component ThemedDialogButton: Rectangle {
        id: dBtn
        property string text: ""
        property string role: "normal" // "primary" | "danger" | "normal"
        property bool disabled: false
        signal clicked()

        implicitHeight: 34
        implicitWidth: Math.max(84, dTxt.implicitWidth + win.theme.spaceXl)
        radius: win.theme.rSm
        color: {
            if (dBtn.disabled) {
                return win.theme.line;
            }
            if (dBtn.role === "primary") {
                if (dMouse.pressed) return win.theme.aquaPress;
                if (dMouse.containsMouse) return win.theme.aquaHover;
                return win.theme.aqua;
            }
            if (dBtn.role === "danger") {
                return (dMouse.containsMouse || dMouse.pressed) ? win.theme.fail : win.theme.failWash;
            }
            if (dMouse.pressed) return win.theme.press;
            if (dMouse.containsMouse) return win.theme.hover;
            return win.theme.sunk;
        }

        Text {
            id: dTxt
            anchors.centerIn: parent
            text: dBtn.text
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tSmall
            font.weight: dBtn.role === "primary" ? Font.Bold : Font.DemiBold
            color: {
                if (dBtn.disabled) return win.theme.paperFaint;
                if (dBtn.role === "primary") return win.theme.inkOnAqua;
                if (dBtn.role === "danger") {
                    return (dMouse.containsMouse || dMouse.pressed) ? win.theme.ground : win.theme.fail;
                }
                return dMouse.containsMouse ? win.theme.paper : win.theme.paperDim;
            }
        }

        MouseArea {
            id: dMouse
            anchors.fill: parent
            enabled: !dBtn.disabled
            hoverEnabled: true
            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
            onClicked: dBtn.clicked()
        }
    }

    component ThemedTextField: TextField {
        id: tf
        font.family: win.theme.fontSans
        font.pixelSize: win.theme.tBase
        color: win.theme.paper
        placeholderTextColor: win.theme.paperFaint
        selectionColor: win.theme.aquaPress
        selectedTextColor: win.theme.inkOnAqua
        leftPadding: win.theme.spaceMd
        rightPadding: win.theme.spaceMd
        topPadding: win.theme.spaceSm
        bottomPadding: win.theme.spaceSm
        implicitHeight: win.theme.controlH

        background: Rectangle {
            radius: win.theme.rSm
            color: win.theme.sunk
            border.width: 1
            border.color: tf.activeFocus ? win.theme.aqua : win.theme.lineBright
        }
    }

    // ══════════════════════════════════════════════════════ Window MenuBar ══

    menuBar: MenuBar {
        id: topMenuBar
        topPadding: win.theme.spaceXs
        bottomPadding: win.theme.spaceXs
        leftPadding: win.theme.spaceSm
        rightPadding: win.theme.spaceSm
        spacing: 2

        background: Rectangle {
            color: win.theme.ground
        }

        delegate: MenuBarItem {
            id: mbItem
            leftPadding: win.theme.spaceMd
            rightPadding: win.theme.spaceMd
            topPadding: win.theme.spaceXs
            bottomPadding: win.theme.spaceXs
            hoverEnabled: true

            readonly property bool menuOpen: mbItem.menu ? mbItem.menu.opened : false

            contentItem: Text {
                text: mbItem.text
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tBase
                color: (mbItem.menuOpen || mbItem.hovered || mbItem.down)
                    ? win.theme.paper
                    : win.theme.paperDim
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
            }

            background: Rectangle {
                radius: win.theme.rSm
                color: mbItem.down
                    ? win.theme.press
                    : ((mbItem.menuOpen || mbItem.hovered) ? win.theme.hover : "transparent")
            }
        }

        ThemedMenu {
            title: win.t("menu_file", "File")

            ThemedMenuItem {
                text: win.t("menu_browse_file", "Open KMZ/KML files…")
                enabled: !win.isBusy
                onTriggered: win.openAddFiles()
            }
            ThemedMenuItem {
                text: win.t("menu_browse_dir", "Open folder…")
                enabled: !win.isBusy
                onTriggered: win.openAddFolder()
            }
            ThemedMenuSeparator {}
            ThemedMenuItem {
                text: win.isValidateMode
                    ? win.t("btn_validate", "Validate")
                    : win.t("menu_run", "Run Pipeline")
                enabled: !win.isBusy
                onTriggered: win.api.dispatch(win.isValidateMode ? "startAudit" : "requestRun", {})
            }
            ThemedMenuSeparator {}
            ThemedMenuItem {
                text: win.t("menu_quit", "Quit")
                onTriggered: Qt.quit()
            }
        }

        ThemedMenu {
            title: win.t("menu_language", "Language")

            ThemedMenuItem {
                text: "English"
                checkable: true
                checked: (win.st.language || "en") === "en"
                onTriggered: win.switchLanguage("en")
            }
            ThemedMenuItem {
                text: "Bahasa Indonesia"
                checkable: true
                checked: win.st.language === "id"
                onTriggered: win.switchLanguage("id")
            }
        }

        ThemedMenu {
            title: win.t("menu_appearance", "Appearance")

            ThemedMenuItem {
                text: win.t("theme_dark", "Dark")
                checkable: true
                checked: win.theme.mode === "dark"
                onTriggered: win.switchTheme("dark")
            }
            ThemedMenuItem {
                text: win.t("theme_light", "Light")
                checkable: true
                checked: win.theme.mode === "light"
                onTriggered: win.switchTheme("light")
            }
        }

        ThemedMenu {
            title: win.t("menu_help", "Help")

            ThemedMenuItem {
                text: win.t("menu_workspace", "Workspace folders…")
                onTriggered: workspaceDialog.open()
            }
            ThemedMenuItem {
                text: win.t("menu_about", "About GeoFlow")
                onTriggered: aboutDialog.open()
            }
        }
    }

    // ═══════════════════════════════════════════════════ Two-Pane Shell ══

    Item {
        anchors.fill: parent

        DropArea {
            id: globalDropArea
            anchors.fill: parent
            enabled: !win.isBusy
            onEntered: function(drag) {
                if (!drag.hasUrls) {
                    drag.accepted = false;
                }
            }
            onDropped: function(drop) {
                if (!win.isBusy && drop.hasUrls) {
                    const paths = win.api.urlsToLocalPaths(drop.urls);
                    if (paths && paths.length > 0) {
                        win.api.dispatch("addDroppedPaths", { paths: paths });
                    }
                }
            }
        }

        RowLayout {
            anchors.fill: parent
            spacing: 0

            // ----------------------------------------------- LEFT RAIL (340) --
            Rectangle {
                Layout.preferredWidth: win.theme.railW
                Layout.fillHeight: true
                color: win.theme.rail

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: win.theme.spaceLg
                    spacing: win.theme.spaceMd

                    // 1. Top Brand Row
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: win.theme.spaceSm

                        BrandMark {
                            Layout.preferredWidth: 28
                            Layout.preferredHeight: 28
                        }

                        Text {
                            id: brandTitle
                            text: "GeoFlow"
                            font.family: win.theme.fontSans
                            font.pixelSize: win.theme.tLarge
                            font.weight: Font.Bold
                            color: win.theme.paper

                            HoverHandler {
                                id: brandHover
                            }

                            ThemedToolTip {
                                visible: brandHover.hovered && (win.st.workspaceDir || "").length > 0
                                text: win.st.workspaceDir || ""
                            }
                        }

                        Item {
                            Layout.fillWidth: true
                        }

                        SegmentedToggle {
                            labels: ["EN", "ID"]
                            pillHeight: 28
                            selectedIndex: (win.st.language || "en") === "id" ? 1 : 0
                            onIndexSelected: function(idx) {
                                win.switchLanguage(idx === 1 ? "id" : "en");
                            }
                        }

                        IconButton {
                            glyph: win.theme.isLight ? "sun" : "moon"
                            tipText: win.theme.isLight
                                ? win.t("theme_toggle_to_dark", "Switch to dark theme")
                                : win.t("theme_toggle_to_light", "Switch to light theme")
                            onClicked: win.toggleTheme()
                        }
                    }

                    // 2. Auto-compacting Dashed DropZone
                    DropZone {
                        id: dropZone
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        compact: (win.st.inputTotalKmz || 0) > 0 || win.inputRows.length > 0
                        externalDrag: globalDropArea.containsDrag
                        disabled: win.isBusy
                        onClicked: win.openAddFiles()
                        onDroppedUrls: function(urls) {
                            const paths = win.api.urlsToLocalPaths(urls);
                            if (paths && paths.length > 0) {
                                win.api.dispatch("addDroppedPaths", { paths: paths });
                            }
                        }
                    }

                    // 3. File / Folder PickerButton Row
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: win.theme.spaceSm

                        PickerButton {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 34
                            glyph: "file"
                            label: win.t("btn_file", "File…")
                            disabled: win.isBusy
                            onClicked: win.openAddFiles()
                        }

                        PickerButton {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 34
                            glyph: "folder"
                            label: win.t("btn_folder", "Folder…")
                            disabled: win.isBusy
                            onClicked: win.openAddFolder()
                        }
                    }

                    // 4. Shared Scrollable Rail Browser
                    Flickable {
                        id: railFlick
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.topMargin: win.theme.spaceXs
                        clip: true
                        contentWidth: width
                        contentHeight: railTreeCol.implicitHeight
                        boundsBehavior: Flickable.StopAtBounds

                        ScrollBar.vertical: ThemedScrollBar {
                            id: railScroll
                        }

                        ColumnLayout {
                            id: railTreeCol
                            width: Math.max(0, railFlick.width - (railScroll.visible ? 10 : 0))
                            spacing: win.theme.spaceMd

                            FileTreePane {
                                id: inputPane
                                Layout.fillWidth: true
                                theme: win.theme
                                tr: win.tr
                                side: "input"
                                title: win.t("input_label", "Input")
                                countValue: win.st.inputTotalKmz || 0
                                chipLabel: "Input/"
                                folderPath: win.st.inputDir || ""
                                rows: win.inputRows
                                busy: win.isBusy
                                allowScan: true
                                allowMove: true

                                onActionScan: win.api.dispatch("scan", {})
                                onActionOpenFile: function(path, name) {
                                    openFileDialog.ask(path, name);
                                }
                                onActionRename: function(path, name) {
                                    renameDialog.openFor("input", path, name);
                                }
                                onActionMove: function(path, name) {
                                    moveDialog.openFor("input", path, name, win.st.inputFolders || []);
                                }
                                onActionDelete: function(path, name, isDir, childCount) {
                                    confirmDialog.openConfirm("delete", "input", path, name, isDir, childCount);
                                }
                                onActionClearAll: {
                                    confirmDialog.openConfirm("clearAll", "input", "", win.t("input_label", "Input"), true, win.inputRows.length);
                                }
                            }

                            FileTreePane {
                                id: outputPane
                                Layout.fillWidth: true
                                theme: win.theme
                                tr: win.tr
                                side: "output"
                                title: win.t("output_label", "Output")
                                countValue: win.st.outputTopCount || 0
                                chipLabel: "Output/"
                                folderPath: win.st.outputDir || ""
                                rows: win.outputRows
                                busy: win.isBusy
                                allowScan: false
                                allowMove: true

                                onActionOpenFile: function(path, name) {
                                    openFileDialog.ask(path, name);
                                }
                                onActionRename: function(path, name) {
                                    renameDialog.openFor("output", path, name);
                                }
                                onActionMove: function(path, name) {
                                    moveDialog.openFor("output", path, name, win.st.outputFolders || []);
                                }
                                onActionDelete: function(path, name, isDir, childCount) {
                                    confirmDialog.openConfirm("delete", "output", path, name, isDir, childCount);
                                }
                                onActionClearAll: {
                                    confirmDialog.openConfirm("clearAll", "output", "", win.t("output_label", "Output"), true, win.outputRows.length);
                                }
                            }
                        }
                    }
                }
            }

            // -------------------------------------------- RIGHT WORKBENCH --
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                color: win.theme.ground

                ColumnLayout {
                    anchors.fill: parent
                    anchors.leftMargin: win.theme.spaceXl
                    anchors.rightMargin: win.theme.spaceXl
                    anchors.topMargin: win.theme.spaceLg
                    anchors.bottomMargin: win.theme.spaceLg
                    spacing: win.theme.spaceLg

                    // 1. Top Pipeline Card
                    Rectangle {
                        Layout.fillWidth: true
                        color: win.theme.surface
                        radius: win.theme.rLg
                        implicitHeight: pipeCol.implicitHeight + win.theme.spaceLg * 2

                        ColumnLayout {
                            id: pipeCol
                            anchors.fill: parent
                            anchors.leftMargin: win.theme.spaceXl
                            anchors.rightMargin: win.theme.spaceXl
                            anchors.topMargin: win.theme.spaceLg
                            anchors.bottomMargin: win.theme.spaceLg
                            spacing: win.theme.spaceMd

                            // Header Row: Mode Switcher + Dot + state + active stage/blocked + proj + elapsed + ActionButton
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: win.theme.spaceSm

                                SegmentedToggle {
                                    labels: [
                                        win.t("mode_standardize", "Standardize"),
                                        win.t("mode_validate", "Validate")
                                    ]
                                    pillHeight: 30
                                    selectedIndex: win.isValidateMode ? 1 : 0
                                    disabled: win.isBusy
                                    onIndexSelected: function(idx) {
                                        win.showingStageBlocked = false;
                                        win.api.dispatch("setMode", { mode: idx === 1 ? "validate" : "standardize" });
                                    }
                                }

                                Rectangle {
                                    width: 8
                                    height: 8
                                    radius: 4
                                    Layout.leftMargin: win.theme.spaceXs
                                    color: {
                                        const ph = win.st.phase || "idle";
                                        if (ph === "running") return win.theme.aqua;
                                        if (ph === "done") return win.theme.ok;
                                        if (ph === "error") return win.theme.fail;
                                        if (ph === "stopping") return win.theme.flag;
                                        return win.theme.paperFaint;
                                    }
                                }

                                Text {
                                    readonly property string ph: win.st.phase || "idle"
                                    text: {
                                        if (ph === "running") return win.t("state_running", "Running");
                                        if (ph === "done") return win.t("state_done", "Done");
                                        if (ph === "error") return win.t("state_error", "Error");
                                        if (ph === "stopping") return win.t("state_stopping", "Stopping…");
                                        return win.t("state_idle", "Ready");
                                    }
                                    font.family: win.theme.fontSans
                                    font.pixelSize: win.theme.tMed
                                    font.weight: Font.DemiBold
                                    color: {
                                        if (ph === "running" || ph === "done") return win.theme.paper;
                                        if (ph === "error") return win.theme.fail;
                                        if (ph === "stopping") return win.theme.flag;
                                        return win.theme.paperDim;
                                    }
                                }

                                Text {
                                    readonly property int curStg: win.isValidateMode
                                        ? (win.st.valCurrentStage || 0)
                                        : (win.st.currentStage || 0)
                                    readonly property string activeStageText: (win.isBusy && curStg >= 1 && curStg <= 4)
                                        ? (win.isValidateMode ? win.t("val_stage_" + curStg, "") : win.t("stage_" + curStg, ""))
                                        : ""
                                    visible: win.showingStageBlocked || activeStageText.length > 0
                                    text: win.showingStageBlocked
                                        ? (win.isValidateMode
                                            ? win.t("val_stage_locked", "Click Stage 3 (Fix All) to toggle Auto Fix All.")
                                            : win.t("stage_min_one", "At least one stage must stay enabled."))
                                        : activeStageText
                                    font.family: win.theme.fontSans
                                    font.pixelSize: win.theme.tSmall
                                    color: win.showingStageBlocked ? win.theme.flag : win.theme.paperFaint
                                    elide: Text.ElideRight
                                    clip: true
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    Layout.preferredWidth: 0
                                }

                                Item {
                                    Layout.fillWidth: !(win.showingStageBlocked || (win.isBusy && ((win.isValidateMode ? (win.st.valCurrentStage || 0) : (win.st.currentStage || 0)) >= 1)))
                                }

                                Text {
                                    readonly property int pDone: win.st.progressDone || 0
                                    readonly property int pTot: win.st.progressTotal || 0
                                    readonly property string cProj: win.st.currentProject || ""
                                    visible: win.isBusy && (pTot > 0 || cProj.length > 0)
                                    text: pDone + "/" + (pTot > 0 ? String(pTot) : "?") + (cProj.length > 0 ? (" · " + cProj) : "")
                                    font.family: win.theme.fontMono
                                    font.pixelSize: win.theme.tMicro
                                    color: win.theme.paperDim
                                    elide: Text.ElideMiddle
                                    clip: true
                                    Layout.minimumWidth: 0
                                    Layout.maximumWidth: 200
                                }

                                Text {
                                    visible: win.isBusy || win.elapsedSec > 0
                                    text: win.fmtElapsed(win.elapsedSec)
                                    font.family: win.theme.fontMono
                                    font.pixelSize: win.theme.tMicro
                                    color: win.theme.paperDim
                                }

                                ActionButton {
                                    busy: win.isBusy
                                    stopping: Boolean(win.st.stopping)
                                    runText: win.isValidateMode
                                        ? (win.autoFixAll
                                            ? win.t("btn_validate_fix", "Validate & Fix")
                                            : win.t("btn_validate", "Validate"))
                                        : win.t("btn_run", "Run")
                                    stopText: win.t("btn_stop", "Stop")
                                    stoppingText: win.t("stopping_status", "Stopping…")
                                    onClicked: {
                                        if (win.isBusy) {
                                            win.api.dispatch("stopPipeline", {});
                                        } else if (win.isValidateMode) {
                                            const repeatFix = win.autoFixAll
                                                && win.validateSource === "output"
                                                && Boolean(win.st.auditReport && (win.st.auditReport.fixedCount || 0) > 0);
                                            win.requestFixAction("startAudit", {}, repeatFix);
                                        } else {
                                            win.api.dispatch("requestRun", {});
                                        }
                                    }
                                }
                            }

                            // Interactive 4-node TIA-598 StageTrack (Standardize or Validate mode)
                            StageTrack {
                                Layout.fillWidth: true
                                Layout.preferredHeight: 68
                                stages: win.isValidateMode
                                    ? [true, true, win.autoFixAll, true]
                                    : win.stagesArr
                                labels: win.isValidateMode
                                    ? [
                                        win.t("val_stage_1_short", "Parse"),
                                        win.t("val_stage_2_short", "Audit"),
                                        win.t("val_stage_3_short", "Fix All"),
                                        win.t("val_stage_4_short", "Verdict")
                                    ]
                                    : [
                                        win.t("stage_1_short", "Split"),
                                        win.t("stage_2_short", "Level"),
                                        win.t("stage_3_short", "Folder"),
                                        win.t("stage_4_short", "Icons")
                                    ]
                                tips: win.isValidateMode
                                    ? [
                                        win.t("val_stage_1", "Stage 1 — Parse KML/KMZ DOM") + "\n" + win.t("val_stage_1_detail", ""),
                                        win.t("val_stage_2", "Stage 2 — ITU-T FTTH Rule Audit") + "\n" + win.t("val_stage_2_detail", ""),
                                        win.t("val_stage_3", "Stage 3 — Auto Fix All (v4.70)") + "\n" + win.t("val_stage_3_detail", ""),
                                        win.t("val_stage_4", "Stage 4 — Verdict & Report") + "\n" + win.t("val_stage_4_detail", "")
                                    ]
                                    : [
                                        win.t("stage_1", "Stage 1 — Split projects") + "\n" + win.t("stage_1_detail", ""),
                                        win.t("stage_2", "Stage 2 — Group by level") + "\n" + win.t("stage_2_detail", ""),
                                        win.t("stage_3", "Stage 3 — Standard ITU-T foldering") + "\n" + win.t("stage_3_detail", ""),
                                        win.t("stage_4", "Stage 4 — Standardize icons") + "\n" + win.t("stage_4_detail", "")
                                    ]
                                running: win.isBusy
                                runSuccess: !win.isBusy && (win.st.phase || "") === "done"
                                currentStage: win.isValidateMode
                                    ? (win.st.valCurrentStage || 0)
                                    : (win.st.currentStage || 0)
                                indeterminate: win.isBusy && (win.st.progressTotal || 0) <= 0
                                fraction: (win.st.progressTotal || 0) > 0
                                    ? Math.min(1.0, (win.st.progressDone || 0) / win.st.progressTotal)
                                    : 0.0
                                blockedCount: win.blockedCountVal
                                blockedStage: win.st.stageBlockedStage || 0
                                onStageToggled: function(stageNum) {
                                    win.showingStageBlocked = false;
                                    if (win.isValidateMode) {
                                        win.api.dispatch("toggleValStage", { stage: stageNum });
                                    } else {
                                        win.api.dispatch("toggleStage", { stage: stageNum });
                                    }
                                }
                            }

                            // Options Row: ToggleSwitch pills + Source/Layout SegmentedToggles
                            RowLayout {
                                Layout.fillWidth: true
                                Layout.topMargin: win.theme.spaceXs
                                spacing: win.theme.spaceMd

                                Flow {
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    spacing: win.theme.spaceSm

                                    ToggleSwitch {
                                        visible: !win.isValidateMode
                                        text: win.t("opt_fix_names_short", "Fix names")
                                        tipText: win.t("opt_fix_names_tip", "")
                                        checked: win.st.preFixName !== undefined ? Boolean(win.st.preFixName) : true
                                        disabled: win.isBusy
                                        onToggled: function(val) {
                                            win.api.dispatch("setOption", { key: "preFixName", value: val });
                                        }
                                    }

                                    ToggleSwitch {
                                        visible: !win.isValidateMode
                                        text: win.t("opt_merge_short", "Merge inputs")
                                        tipText: win.t("opt_merge_inputs_tip", "")
                                        checked: win.st.preMerge !== undefined ? Boolean(win.st.preMerge) : true
                                        disabled: win.isBusy
                                        onToggled: function(val) {
                                            win.api.dispatch("setOption", { key: "preMerge", value: val });
                                        }
                                    }

                                    ToggleSwitch {
                                        visible: win.isValidateMode
                                        text: win.t("opt_auto_fix_short", "Auto Fix All")
                                        tipText: win.t("opt_auto_fix_tip", "")
                                        checked: win.autoFixAll
                                        disabled: win.isBusy
                                        onToggled: function(val) {
                                            win.api.dispatch("setOption", { key: "autoFixAll", value: val });
                                        }
                                    }

                                    ToggleSwitch {
                                        text: win.t("opt_open_short", "Open on finish")
                                        tipText: win.t("opt_open", "")
                                        checked: Boolean(win.st.openOnFinish)
                                        disabled: win.isBusy
                                        onToggled: function(val) {
                                            win.api.dispatch("setOption", { key: "openOnFinish", value: val });
                                        }
                                    }

                                    ToggleSwitch {
                                        text: win.t("opt_zip_short", "ZIP batch")
                                        tipText: win.t("opt_zip", "")
                                        checked: Boolean(win.st.zipMulti)
                                        disabled: win.isBusy
                                        onToggled: function(val) {
                                            win.api.dispatch("setOption", { key: "zipMulti", value: val });
                                        }
                                    }
                                }

                                SoftButton {
                                    visible: win.isValidateMode
                                    Layout.alignment: Qt.AlignVCenter
                                    text: win.metadataCount > 0
                                        ? win.t("meta_btn_loaded", "Metadata ({n})").replace("{n}", win.metadataCount)
                                        : win.t("meta_btn_load", "Metadata…")
                                    disabled: win.isBusy
                                    onClicked: win.openMetadataFile()
                                }

                                GhostButton {
                                    visible: win.isValidateMode && win.metadataCount > 0
                                    Layout.alignment: Qt.AlignVCenter
                                    text: win.t("meta_btn_clear", "Clear")
                                    disabled: win.isBusy
                                    onClicked: win.api.dispatch("clearMetadata", {})
                                }

                                GhostButton {
                                    visible: win.isValidateMode && win.metadataCount === 0
                                    Layout.alignment: Qt.AlignVCenter
                                    text: win.t("meta_btn_template", "Example XLSX")
                                    disabled: win.isBusy
                                    onClicked: win.api.dispatch("openMetadataTemplate", {})
                                }

                                SegmentedToggle {
                                    id: valSrcSeg
                                    visible: win.isValidateMode
                                    Layout.alignment: Qt.AlignVCenter
                                    labels: [
                                        win.t("val_source_input", "Input/"),
                                        win.t("val_source_output", "Output/")
                                    ]
                                    tips: [
                                        win.t("val_source_input_tip", "Validate KMZ/KML files from Input/. Fixed files are written to Output/."),
                                        win.t("val_source_output_tip", "Validate KMZ/KML files already in Output/. Fixed files are updated in place.")
                                    ]
                                    pillHeight: 30
                                    selectedIndex: win.validateSource === "output" ? 1 : 0
                                    disabled: win.isBusy
                                    onIndexSelected: function(idx) {
                                        win.api.dispatch("setValidateSource", { source: idx === 1 ? "output" : "input" });
                                    }
                                }

                                SegmentedToggle {
                                    id: layoutSeg
                                    Layout.alignment: Qt.AlignVCenter
                                    labels: [
                                        win.t("layout_flat_short", "Flat"),
                                        win.t("layout_tree_short", "Tree")
                                    ]
                                    tips: [
                                        win.t("layout_flat_tip", "Flat — write every project KMZ directly into Output/ with no subfolders."),
                                        win.t("layout_tree_tip", "Tree — preserve the original Input/ folder hierarchy inside Output/.")
                                    ]
                                    pillHeight: 30
                                    selectedIndex: win.st.keepStructure ? 1 : 0
                                    disabled: win.isBusy
                                    onIndexSelected: function(idx) {
                                        win.api.dispatch("setOption", { key: "keepStructure", value: idx === 1 });
                                    }
                                }
                            }
                        }
                    }

                    // 2. Conditional ResumeStrip (Standardize mode only)
                    Rectangle {
                        visible: !win.isValidateMode && Boolean(win.resumeInfo.available) && !win.isBusy
                        Layout.fillWidth: true
                        color: win.theme.aquaWash
                        radius: win.theme.rMd
                        implicitHeight: visible ? (resCol.implicitHeight + win.theme.spaceMd * 2) : 0

                        ColumnLayout {
                            id: resCol
                            anchors.fill: parent
                            anchors.leftMargin: win.theme.spaceLg
                            anchors.rightMargin: win.theme.spaceMd
                            anchors.topMargin: win.theme.spaceMd
                            anchors.bottomMargin: win.theme.spaceMd
                            spacing: win.theme.spaceXs

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: win.theme.spaceMd

                                Text {
                                    text: win.resumeInfo.isStray
                                        ? win.t("stray_title", "Delete leftover staging?")
                                        : win.t("resume_card_title", "Unfinished run found")
                                    font.family: win.theme.fontSans
                                    font.pixelSize: win.theme.tBase
                                    font.weight: Font.DemiBold
                                    color: win.theme.paper
                                }

                                Text {
                                    text: win.resumeInfo.isStray
                                        ? win.t("resume_choice_clean", "Will start clean — staging is erased on Run.")
                                        : win.t("resume_card_summary", "{done} of {total} units done · {pending} pending")
                                            .replace("{done}", win.resumeInfo.doneUnits || 0)
                                            .replace("{total}", win.resumeInfo.totalUnits || 0)
                                            .replace("{pending}", win.resumeInfo.pendingUnits || 0)
                                    font.family: win.theme.fontMono
                                    font.pixelSize: win.theme.tSmall
                                    color: win.theme.paperDim
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                }

                                SegmentedToggle {
                                    visible: !Boolean(win.resumeInfo.isStray)
                                    labels: [
                                        win.t("resume_btn_resume", "Resume"),
                                        win.t("resume_btn_discard", "Discard")
                                    ]
                                    pillHeight: 28
                                    selectedIndex: Boolean(win.resumeInfo.wantResume) ? 0 : 1
                                    onIndexSelected: function(idx) {
                                        win.api.dispatch("setOption", { key: "wantResume", value: idx === 0 });
                                    }
                                }

                                GhostButton {
                                    visible: Boolean(win.resumeInfo.isStray)
                                    text: win.t("resume_btn_start_clean", "Start clean")
                                    onClicked: win.api.dispatch("discardResume", {})
                                }
                            }

                            Text {
                                visible: !Boolean(win.resumeInfo.isStray) && !Boolean(win.resumeInfo.wantResume)
                                text: win.t("resume_choice_clean", "Will start clean — staging is erased on Run.")
                                font.family: win.theme.fontSans
                                font.pixelSize: win.theme.tSmall
                                color: win.theme.flag
                                wrapMode: Text.WordWrap
                                Layout.fillWidth: true
                            }
                        }
                    }

                    // 3. SplitView (Report Panel + Collapsible Log Drawer)
                    SplitView {
                        id: workSplit
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        orientation: Qt.Vertical

                        handle: Item {
                            implicitHeight: win.theme.spaceSm
                            implicitWidth: workSplit.width

                            Rectangle {
                                anchors.centerIn: parent
                                width: 36
                                height: 2
                                radius: 1
                                color: (SplitHandle.hovered || SplitHandle.pressed) ? win.theme.lineBright : "transparent"
                            }
                        }

                        // Report Panel
                        Rectangle {
                            id: reportPanel
                            SplitView.fillWidth: true
                            SplitView.fillHeight: true
                            SplitView.minimumHeight: 180
                            color: win.theme.surface
                            radius: win.theme.rLg

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.leftMargin: win.theme.spaceLg
                                anchors.rightMargin: win.theme.spaceLg
                                anchors.topMargin: win.theme.spaceMd
                                anchors.bottomMargin: win.theme.spaceMd
                                spacing: win.theme.spaceSm

                                // Live Top Bar (visible when busy)
                                ColumnLayout {
                                    visible: win.isBusy
                                    Layout.fillWidth: true
                                    Layout.leftMargin: win.theme.spaceXs
                                    Layout.rightMargin: win.theme.spaceXs
                                    Layout.bottomMargin: win.theme.spaceXs
                                    spacing: win.theme.spaceXs

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: win.theme.spaceSm

                                        Rectangle {
                                            width: 8
                                            height: 8
                                            radius: 4
                                            color: (win.st.phase || "") === "error" ? win.theme.fail : win.theme.aqua
                                        }

                                        Text {
                                            text: win.st.phaseTitle || win.t("live_phase_starting", "Starting pipeline…")
                                            font.family: win.theme.fontSans
                                            font.pixelSize: win.theme.tBase
                                            font.weight: Font.DemiBold
                                            color: win.theme.paper
                                            elide: Text.ElideRight
                                            Layout.fillWidth: true
                                            Layout.minimumWidth: 0
                                        }

                                        Text {
                                            text: win.st.liveMetaText || ""
                                            font.family: win.theme.fontMono
                                            font.pixelSize: win.theme.tMicro
                                            color: win.theme.paperDim
                                            horizontalAlignment: Text.AlignRight
                                        }
                                    }

                                    Text {
                                        visible: (win.st.liveStepText || "").length > 0
                                        text: win.st.liveStepText || ""
                                        font.family: win.theme.fontSans
                                        font.pixelSize: win.theme.tSmall
                                        color: win.theme.paperFaint
                                        elide: Text.ElideMiddle
                                        Layout.fillWidth: true
                                    }

                                    LiveProgressBar {
                                        Layout.fillWidth: true
                                        indeterminate: (win.st.progressTotal || 0) <= 0
                                        fraction: (win.st.progressTotal || 0) > 0
                                            ? Math.min(1.0, (win.st.progressDone || 0) / win.st.progressTotal)
                                            : 0.0
                                    }
                                }

                                // Standardization Results Top Bar (visible when idle + standardize mode + results view)
                                RowLayout {
                                    visible: !win.isBusy && !win.isValidateMode && win.stdView === "results"
                                    Layout.fillWidth: true
                                    Layout.leftMargin: win.theme.spaceXs
                                    Layout.rightMargin: win.theme.spaceXs
                                    spacing: win.theme.spaceMd

                                    Text {
                                        text: win.reportSummaryText()
                                        font.family: win.theme.fontSans
                                        font.pixelSize: win.theme.tBase
                                        font.weight: Font.DemiBold
                                        color: win.theme.paper
                                        elide: Text.ElideRight
                                    }

                                    Text {
                                        visible: (win.st.totalReview || 0) > 0
                                        text: win.t("results_review_chip", "{review} need review")
                                            .replace("{review}", win.st.totalReview || 0)
                                        font.family: win.theme.fontSans
                                        font.pixelSize: win.theme.tBase
                                        font.weight: Font.DemiBold
                                        color: win.theme.flag
                                    }

                                    Item {
                                        Layout.fillWidth: true
                                    }

                                    SoftButton {
                                        text: win.t("btn_open_output", "Open Output")
                                        disabled: win.isBusy || (win.st.outputDir || "").length === 0
                                        onClicked: win.api.openLocalPath(win.st.outputDir || "")
                                    }

                                    SoftButton {
                                        text: win.t("btn_validate_output", "Validate Output")
                                        disabled: win.isBusy || Boolean(win.st.auditRunning) || Boolean(win.st.fixAllRunning) || (win.st.outputKmzCount || 0) <= 0
                                        onClicked: win.api.dispatch("validateOutput", {})
                                    }

                                    GhostButton {
                                        text: win.t("btn_save_as", "Save As…")
                                        disabled: win.isBusy || (win.st.outputKmzCount || 0) <= 0
                                        onClicked: win.saveOutputAs()
                                    }
                                }

                                // Report Body (Idle / Running / Standardize Results / Validate Results)
                                Item {
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    clip: true

                                    StackLayout {
                                        anchors.fill: parent
                                        currentIndex: win.isBusy
                                            ? 1
                                            : (win.isValidateMode
                                                ? (win.valView === "results" ? 3 : 0)
                                                : (win.stdView === "results" ? 2 : 0))

                                        // PAGE 0: IDLE (Empty or Queue Table for active mode)
                                        Item {
                                            id: idlePageRoot
                                            readonly property var activeIdleRows: win.isValidateMode ? win.valIdleRows : win.idleRows
                                            readonly property bool hasQueue: activeIdleRows.length > 0

                                            // Empty Idle View
                                            ColumnLayout {
                                                visible: !parent.hasQueue
                                                anchors.centerIn: parent
                                                width: Math.min(parent.width - win.theme.spaceXl * 2, 480)
                                                spacing: win.theme.spaceSm

                                                BrandMark {
                                                    Layout.alignment: Qt.AlignHCenter
                                                    implicitWidth: 36
                                                    implicitHeight: 36
                                                    width: 36
                                                    height: 36
                                                }

                                                Text {
                                                    Layout.fillWidth: true
                                                    horizontalAlignment: Text.AlignHCenter
                                                    text: win.isValidateMode
                                                        ? (win.validateSource === "output"
                                                            ? win.t("val_empty_output_title", "No files in Output/ to validate")
                                                            : win.t("val_empty_input_title", "No files in Input/ to validate"))
                                                        : win.t("idle_empty_title", "No input files queued")
                                                    font.family: win.theme.fontSans
                                                    font.pixelSize: win.theme.tMed
                                                    font.weight: Font.DemiBold
                                                    color: win.theme.paperDim
                                                }

                                                Text {
                                                    Layout.fillWidth: true
                                                    horizontalAlignment: Text.AlignHCenter
                                                    wrapMode: Text.WordWrap
                                                    text: win.isValidateMode
                                                        ? (win.validateSource === "output"
                                                            ? win.t("val_empty_output_sub", "Run Standardization first to populate Output/, or switch source to Input/.")
                                                            : win.t("val_empty_input_sub", "Drop KMZ/KML files into Input/ on the left panel, or switch source to Output/."))
                                                        : win.t("idle_empty_sub", "Drop KMZ/KML files on the left panel or use File… / Folder…")
                                                    font.family: win.theme.fontSans
                                                    font.pixelSize: win.theme.tSmall
                                                    color: win.theme.paperFaint
                                                }

                                                RowLayout {
                                                    Layout.alignment: Qt.AlignHCenter
                                                    Layout.topMargin: win.theme.spaceXs
                                                    spacing: win.theme.spaceSm
                                                    visible: win.isValidateMode && (
                                                        (win.validateSource === "input" && (win.st.outputKmzCount || 0) > 0)
                                                        || (win.validateSource === "output" && (win.st.inputTotalKmz || 0) > 0)
                                                        || Boolean(win.st.auditReport)
                                                    )

                                                    SoftButton {
                                                        visible: win.validateSource === "input" && (win.st.outputKmzCount || 0) > 0
                                                        text: win.t("val_switch_to_output", "Use Output/ ({n} files)").replace("{n}", win.st.outputKmzCount || 0)
                                                        onClicked: win.api.dispatch("setValidateSource", { source: "output" })
                                                    }

                                                    SoftButton {
                                                        visible: win.validateSource === "output" && (win.st.inputTotalKmz || 0) > 0
                                                        text: win.t("val_switch_to_input", "Use Input/ ({n} files)").replace("{n}", win.st.inputTotalKmz || 0)
                                                        onClicked: win.api.dispatch("setValidateSource", { source: "input" })
                                                    }

                                                    GhostButton {
                                                        visible: Boolean(win.st.auditReport)
                                                        text: win.t("btn_view_audit", "Verdict Report")
                                                        onClicked: win.api.dispatch("openAuditView", {})
                                                    }
                                                }
                                            }

                                            // Populated Idle Queue View
                                            ColumnLayout {
                                                visible: parent.hasQueue
                                                anchors.fill: parent
                                                anchors.leftMargin: win.theme.spaceXs
                                                anchors.rightMargin: win.theme.spaceXs
                                                anchors.topMargin: win.theme.spaceXs
                                                spacing: win.theme.spaceSm

                                                RowLayout {
                                                    Layout.fillWidth: true
                                                    spacing: win.theme.spaceMd

                                                    Text {
                                                        text: win.isValidateMode
                                                            ? win.t("val_idle_queue_title", "{n} file(s) ready to validate ({source})")
                                                                .replace("{n}", win.validateSource === "output"
                                                                    ? (win.st.outputKmzCount || idlePageRoot.activeIdleRows.length)
                                                                    : (win.st.inputTotalKmz || idlePageRoot.activeIdleRows.length))
                                                                .replace("{source}", win.validateSource === "output"
                                                                    ? win.t("val_source_output", "Output/")
                                                                    : win.t("val_source_input", "Input/"))
                                                            : win.t("idle_queue_title", "{n} input file(s) queued")
                                                                .replace("{n}", win.st.inputTotalKmz || win.idleRows.length)
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tBase
                                                        font.weight: Font.DemiBold
                                                        color: win.theme.paper
                                                    }

                                                    Text {
                                                        text: win.isValidateMode
                                                            ? (win.st.valIdleSubtitle || "")
                                                            : (win.st.idleQueueSubtitle || "")
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tSmall
                                                        color: win.theme.paperFaint
                                                        elide: Text.ElideRight
                                                        horizontalAlignment: Text.AlignRight
                                                        Layout.fillWidth: true
                                                        Layout.minimumWidth: 0
                                                    }

                                                    GhostButton {
                                                        visible: win.isValidateMode && Boolean(win.st.auditReport)
                                                        text: win.t("btn_view_audit", "Verdict Report")
                                                        onClicked: win.api.dispatch("openAuditView", {})
                                                    }
                                                }

                                                // Fixed 28px Column Header Row (strictly above ListView)
                                                Item {
                                                    Layout.fillWidth: true
                                                    Layout.preferredHeight: 28

                                                    RowLayout {
                                                        anchors.fill: parent
                                                        anchors.leftMargin: win.theme.spaceMd
                                                        anchors.rightMargin: win.theme.spaceMd
                                                        spacing: win.theme.spaceMd

                                                        Text {
                                                            text: win.t("queue_col_item", "Input")
                                                            font.family: win.theme.fontSans
                                                            font.pixelSize: win.theme.tMicro
                                                            font.weight: Font.Bold
                                                            color: win.theme.paperFaint
                                                            Layout.fillWidth: true
                                                            Layout.minimumWidth: 0
                                                        }

                                                        Text {
                                                            text: win.t("queue_col_type", "Type")
                                                            font.family: win.theme.fontSans
                                                            font.pixelSize: win.theme.tMicro
                                                            font.weight: Font.Bold
                                                            color: win.theme.paperFaint
                                                            Layout.preferredWidth: 84
                                                        }

                                                        Text {
                                                            text: win.t("queue_col_size", "Size")
                                                            font.family: win.theme.fontSans
                                                            font.pixelSize: win.theme.tMicro
                                                            font.weight: Font.Bold
                                                            color: win.theme.paperFaint
                                                            horizontalAlignment: Text.AlignRight
                                                            Layout.preferredWidth: 96
                                                        }
                                                    }
                                                }

                                                ListView {
                                                    id: idleList
                                                    Layout.fillWidth: true
                                                    Layout.fillHeight: true
                                                    clip: true
                                                    model: win.isValidateMode ? win.valIdleRows : win.idleRows
                                                    boundsBehavior: Flickable.StopAtBounds

                                                    ScrollBar.vertical: ThemedScrollBar {
                                                        id: idleScroll
                                                    }

                                                    delegate: Rectangle {
                                                        id: idleRowDelegate
                                                        required property var modelData
                                                        width: Math.max(0, idleList.width - (idleScroll.visible ? 10 : 0))
                                                        height: 34
                                                        radius: win.theme.rSm
                                                        color: idleRowHover.hovered ? win.theme.hover : "transparent"

                                                        HoverHandler {
                                                            id: idleRowHover
                                                        }

                                                        RowLayout {
                                                            anchors.fill: parent
                                                            anchors.leftMargin: win.theme.spaceMd
                                                            anchors.rightMargin: win.theme.spaceMd
                                                            spacing: win.theme.spaceMd

                                                            Text {
                                                                text: idleRowDelegate.modelData.name || ""
                                                                font.family: win.theme.fontMono
                                                                font.pixelSize: win.theme.tSmall
                                                                font.weight: Font.DemiBold
                                                                color: win.theme.paper
                                                                elide: Text.ElideMiddle
                                                                Layout.fillWidth: true
                                                                Layout.minimumWidth: 0
                                                            }

                                                            Text {
                                                                text: idleRowDelegate.modelData.kind || ""
                                                                font.family: win.theme.fontMono
                                                                font.pixelSize: win.theme.tSmall
                                                                color: win.theme.paperFaint
                                                                elide: Text.ElideRight
                                                                Layout.preferredWidth: 84
                                                            }

                                                            Text {
                                                                text: idleRowDelegate.modelData.sizeText || ""
                                                                font.family: win.theme.fontMono
                                                                font.pixelSize: win.theme.tSmall
                                                                color: win.theme.paperDim
                                                                horizontalAlignment: Text.AlignRight
                                                                elide: Text.ElideRight
                                                                Layout.preferredWidth: 96
                                                            }
                                                        }

                                                        ThemedToolTip {
                                                            visible: idleRowHover.hovered && Boolean(idleRowDelegate.modelData.path)
                                                            text: idleRowDelegate.modelData.path || ""
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        // PAGE 1: RUNNING PHASE STEPS
                                        Item {
                                            ColumnLayout {
                                                anchors.verticalCenter: parent.verticalCenter
                                                anchors.horizontalCenter: parent.horizontalCenter
                                                width: Math.max(0, parent.width - win.theme.spaceXl * 2)
                                                spacing: win.theme.spaceXs

                                                Repeater {
                                                    model: win.isValidateMode ? win.valStepRows : win.stepRows

                                                    delegate: PhaseStepRow {
                                                        required property var modelData
                                                        Layout.fillWidth: true
                                                        title: modelData.label || ""
                                                        detail: modelData.detail || ""
                                                        rawStatus: modelData.status || "pending"
                                                    }
                                                }
                                            }
                                        }

                                        // PAGE 2: RESULTS TABLE
                                        ColumnLayout {
                                            spacing: win.theme.spaceXs

                                            // Fixed 28px 7-column Header Row (strictly above ListView)
                                            Item {
                                                Layout.fillWidth: true
                                                Layout.preferredHeight: 28

                                                RowLayout {
                                                    anchors.fill: parent
                                                    anchors.leftMargin: win.theme.spaceMd
                                                    anchors.rightMargin: win.theme.spaceMd
                                                    spacing: win.theme.spaceSm

                                                    Text {
                                                        text: win.t("results_col_project", "Project")
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tMicro
                                                        font.weight: Font.Bold
                                                        color: win.theme.paperFaint
                                                        elide: Text.ElideRight
                                                        Layout.fillWidth: true
                                                        Layout.minimumWidth: 80
                                                    }

                                                    Text {
                                                        text: win.t("results_col_markers", "Markers")
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tMicro
                                                        font.weight: Font.Bold
                                                        color: win.theme.paperFaint
                                                        horizontalAlignment: Text.AlignRight
                                                        Layout.preferredWidth: 64
                                                    }

                                                    Text {
                                                        text: win.t("results_col_icons", "Icons")
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tMicro
                                                        font.weight: Font.Bold
                                                        color: win.theme.paperFaint
                                                        horizontalAlignment: Text.AlignRight
                                                        Layout.preferredWidth: 54
                                                    }

                                                    Text {
                                                        text: win.t("results_col_styles", "Styles")
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tMicro
                                                        font.weight: Font.Bold
                                                        color: win.theme.paperFaint
                                                        horizontalAlignment: Text.AlignRight
                                                        Layout.preferredWidth: 54
                                                    }

                                                    Text {
                                                        text: win.t("results_col_names", "Names")
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tMicro
                                                        font.weight: Font.Bold
                                                        color: win.theme.paperFaint
                                                        horizontalAlignment: Text.AlignRight
                                                        Layout.preferredWidth: 54
                                                    }

                                                    Text {
                                                        text: win.t("results_col_folders", "Folders")
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tMicro
                                                        font.weight: Font.Bold
                                                        color: win.theme.paperFaint
                                                        horizontalAlignment: Text.AlignRight
                                                        Layout.preferredWidth: 58
                                                    }

                                                    Text {
                                                        text: win.t("results_col_review", "Review")
                                                        font.family: win.theme.fontSans
                                                        font.pixelSize: win.theme.tMicro
                                                        font.weight: Font.Bold
                                                        color: win.theme.paperFaint
                                                        horizontalAlignment: Text.AlignRight
                                                        Layout.preferredWidth: 58
                                                    }
                                                }
                                            }

                                            ListView {
                                                id: resList
                                                Layout.fillWidth: true
                                                Layout.fillHeight: true
                                                clip: true
                                                model: win.resultRows
                                                boundsBehavior: Flickable.StopAtBounds

                                                ScrollBar.vertical: ThemedScrollBar {
                                                    id: resScroll
                                                }

                                                delegate: Rectangle {
                                                    id: resRowDelegate
                                                    required property var modelData
                                                    readonly property int vMarkers: modelData.markers || 0
                                                    readonly property int vIcons: modelData.icons_changed || 0
                                                    readonly property int vStyles: modelData.styles_changed || 0
                                                    readonly property int vNames: modelData.names_changed || 0
                                                    readonly property int vFolders: modelData.folders_changed || 0
                                                    readonly property int vReview: modelData.review || 0

                                                    width: Math.max(0, resList.width - (resScroll.visible ? 10 : 0))
                                                    height: 36
                                                    radius: win.theme.rSm
                                                    color: resRowHover.hovered ? win.theme.hover : "transparent"

                                                    HoverHandler {
                                                        id: resRowHover
                                                    }

                                                    RowLayout {
                                                        anchors.fill: parent
                                                        anchors.leftMargin: win.theme.spaceMd
                                                        anchors.rightMargin: win.theme.spaceMd
                                                        spacing: win.theme.spaceSm

                                                        Text {
                                                            text: resRowDelegate.modelData.project || ""
                                                            font.family: win.theme.fontMono
                                                            font.pixelSize: win.theme.tSmall
                                                            font.weight: Font.DemiBold
                                                            color: win.theme.paper
                                                            elide: Text.ElideRight
                                                            Layout.fillWidth: true
                                                            Layout.minimumWidth: 80
                                                        }

                                                        Text {
                                                            text: resRowDelegate.vMarkers === 0 ? "–" : String(resRowDelegate.vMarkers)
                                                            font.family: win.theme.fontMono
                                                            font.pixelSize: win.theme.tSmall
                                                            color: resRowDelegate.vMarkers === 0 ? win.theme.paperFaint : win.theme.paperDim
                                                            horizontalAlignment: Text.AlignRight
                                                            Layout.preferredWidth: 64
                                                        }

                                                        Text {
                                                            text: resRowDelegate.vIcons === 0 ? "–" : String(resRowDelegate.vIcons)
                                                            font.family: win.theme.fontMono
                                                            font.pixelSize: win.theme.tSmall
                                                            color: resRowDelegate.vIcons === 0 ? win.theme.paperFaint : win.theme.paperDim
                                                            horizontalAlignment: Text.AlignRight
                                                            Layout.preferredWidth: 54
                                                        }

                                                        Text {
                                                            text: resRowDelegate.vStyles === 0 ? "–" : String(resRowDelegate.vStyles)
                                                            font.family: win.theme.fontMono
                                                            font.pixelSize: win.theme.tSmall
                                                            color: resRowDelegate.vStyles === 0 ? win.theme.paperFaint : win.theme.paperDim
                                                            horizontalAlignment: Text.AlignRight
                                                            Layout.preferredWidth: 54
                                                        }

                                                        Text {
                                                            text: resRowDelegate.vNames === 0 ? "–" : String(resRowDelegate.vNames)
                                                            font.family: win.theme.fontMono
                                                            font.pixelSize: win.theme.tSmall
                                                            color: resRowDelegate.vNames === 0 ? win.theme.paperFaint : win.theme.paperDim
                                                            horizontalAlignment: Text.AlignRight
                                                            Layout.preferredWidth: 54
                                                        }

                                                        Text {
                                                            text: resRowDelegate.vFolders === 0 ? "–" : String(resRowDelegate.vFolders)
                                                            font.family: win.theme.fontMono
                                                            font.pixelSize: win.theme.tSmall
                                                            color: resRowDelegate.vFolders === 0 ? win.theme.paperFaint : win.theme.paperDim
                                                            horizontalAlignment: Text.AlignRight
                                                            Layout.preferredWidth: 58
                                                        }

                                                        Text {
                                                            text: resRowDelegate.vReview === 0 ? "–" : String(resRowDelegate.vReview)
                                                            font.family: win.theme.fontMono
                                                            font.pixelSize: win.theme.tSmall
                                                            color: resRowDelegate.vReview > 0 ? win.theme.flag : win.theme.paperFaint
                                                            horizontalAlignment: Text.AlignRight
                                                            Layout.preferredWidth: 58
                                                        }
                                                    }

                                                    ThemedToolTip {
                                                        visible: resRowHover.hovered && Boolean(resRowDelegate.modelData.project)
                                                        text: resRowDelegate.modelData.project || ""
                                                    }
                                                }
                                            }
                                        }

                                    // PAGE 3: VALIDATION & VERDICT REPORT WITH DETAIL INSPECTOR
                                    Item {
                                        id: auditPageView
                                        property int selectedIndex: 0
                                        property string verdictFilter: "all"

                                        readonly property var auditReport: win.st.auditReport || ({})
                                        readonly property var allItems: (win.st.auditReport && win.st.auditReport.items) ? win.st.auditReport.items : []
                                        readonly property var filteredItems: {
                                            if (verdictFilter === "invalid") {
                                                return allItems.filter(function(it) { return it.verdict === "INVALID"; });
                                            } else if (verdictFilter === "valid") {
                                                return allItems.filter(function(it) { return it.verdict === "VALID"; });
                                            } else if (verdictFilter === "require") {
                                                return allItems.filter(function(it) { return it.verdict === "REQUIRE_UPDATE"; });
                                            }
                                            return allItems;
                                        }
                                        readonly property var selectedItem: (filteredItems.length > 0 && selectedIndex < filteredItems.length && selectedIndex >= 0)
                                            ? filteredItems[selectedIndex]
                                            : null

                                        ColumnLayout {
                                            anchors.fill: parent
                                            anchors.margins: win.theme.spaceXs
                                            spacing: win.theme.spaceSm

                                            // Header Action Bar
                                            RowLayout {
                                                Layout.fillWidth: true
                                                Layout.leftMargin: win.theme.spaceXs
                                                Layout.rightMargin: win.theme.spaceXs
                                                spacing: win.theme.spaceMd

                                                Text {
                                                    text: win.t("audit_title", "FTTH Validation & Verdict")
                                                    font.family: win.theme.fontSans
                                                    font.pixelSize: win.theme.tBase
                                                    font.weight: Font.DemiBold
                                                    color: win.theme.paper
                                                }

                                                Text {
                                                    text: auditPageView.auditReport.summaryText || ""
                                                    font.family: win.theme.fontSans
                                                    font.pixelSize: win.theme.tSmall
                                                    color: win.theme.paperDim
                                                    elide: Text.ElideRight
                                                    Layout.fillWidth: true
                                                    Layout.minimumWidth: 0
                                                }

                                                SoftButton {
                                                    visible: (auditPageView.auditReport.invalidCount || 0) > 0
                                                    text: win.st.fixAllRunning
                                                        ? win.t("btn_fixing", "Fixing…")
                                                        : win.t("btn_fix_all", "Batch FIX ALL ({n})").replace("{n}", auditPageView.auditReport.invalidCount || 0)
                                                    disabled: win.isBusy || Boolean(win.st.fixAllRunning) || Boolean(win.st.auditRunning)
                                                    onClicked: win.requestFixAction("runFixAll", {}, (auditPageView.auditReport.fixedCount || 0) > 0)
                                                }

                                                SoftButton {
                                                    text: win.st.auditRunning ? win.t("btn_auditing", "Validating…") : win.t("btn_reaudit", "Re-validate")
                                                    disabled: win.isBusy || Boolean(win.st.fixAllRunning) || Boolean(win.st.auditRunning)
                                                    onClicked: win.api.dispatch("startAudit", {})
                                                }

                                                SoftButton {
                                                    text: win.t("btn_open_output", "Open Output")
                                                    disabled: win.isBusy || (win.st.outputDir || "").length === 0
                                                    onClicked: win.api.openLocalPath(win.st.outputDir || "")
                                                }

                                                GhostButton {
                                                    text: win.t("btn_export_verdict", "Export Report")
                                                    disabled: auditPageView.allItems.length === 0
                                                    onClicked: win.api.dispatch("exportAuditReport", {})
                                                }

                                                GhostButton {
                                                    text: win.t("btn_save_as", "Save As…")
                                                    disabled: win.isBusy || (win.st.outputKmzCount || 0) <= 0
                                                    onClicked: win.saveOutputAs()
                                                }
                                            }

                                            // Filter Bar
                                            RowLayout {
                                                Layout.fillWidth: true
                                                Layout.leftMargin: win.theme.spaceXs
                                                spacing: win.theme.spaceSm

                                                GhostButton {
                                                    text: win.t("verdict_filter_all", "All") + " (" + auditPageView.allItems.length + ")"
                                                    active: auditPageView.verdictFilter === "all"
                                                    onClicked: { auditPageView.verdictFilter = "all"; auditPageView.selectedIndex = 0; }
                                                }

                                                GhostButton {
                                                    text: win.t("verdict_filter_invalid", "Invalid") + " (" + (auditPageView.auditReport.invalidCount || 0) + ")"
                                                    active: auditPageView.verdictFilter === "invalid"
                                                    onClicked: { auditPageView.verdictFilter = "invalid"; auditPageView.selectedIndex = 0; }
                                                }

                                                GhostButton {
                                                    text: win.t("verdict_filter_valid", "Valid") + " (" + (auditPageView.auditReport.validCount || 0) + ")"
                                                    active: auditPageView.verdictFilter === "valid"
                                                    onClicked: { auditPageView.verdictFilter = "valid"; auditPageView.selectedIndex = 0; }
                                                }

                                                GhostButton {
                                                    text: win.t("verdict_filter_require", "Require Update") + " (" + (auditPageView.auditReport.requireUpdateCount || 0) + ")"
                                                    active: auditPageView.verdictFilter === "require"
                                                    onClicked: { auditPageView.verdictFilter = "require"; auditPageView.selectedIndex = 0; }
                                                }

                                                Item { Layout.fillWidth: true }
                                            }

                                            // Repeated Fix All caution banner
                                            Rectangle {
                                                visible: (auditPageView.auditReport.fixedCount || 0) > 0
                                                Layout.fillWidth: true
                                                Layout.leftMargin: win.theme.spaceXs
                                                Layout.rightMargin: win.theme.spaceXs
                                                implicitHeight: fixRepeatBannerLbl.implicitHeight + win.theme.spaceXs * 2
                                                radius: win.theme.rSm
                                                color: win.theme.withAlpha(win.theme.flag, 0.12)

                                                Text {
                                                    id: fixRepeatBannerLbl
                                                    anchors.fill: parent
                                                    anchors.leftMargin: win.theme.spaceSm
                                                    anchors.rightMargin: win.theme.spaceSm
                                                    anchors.topMargin: win.theme.spaceXs
                                                    anchors.bottomMargin: win.theme.spaceXs
                                                    text: win.t("fix_repeat_banner", "Warning: Running Fix All repeatedly on already-fixed files may corrupt output structure.")
                                                    font.family: win.theme.fontSans
                                                    font.pixelSize: win.theme.tSmall
                                                    font.weight: Font.DemiBold
                                                    color: win.theme.flag
                                                    wrapMode: Text.WordWrap
                                                }
                                            }

                                            // Master-Detail Split
                                            SplitView {
                                                Layout.fillWidth: true
                                                Layout.fillHeight: true
                                                orientation: Qt.Horizontal

                                                handle: Item {
                                                    implicitWidth: win.theme.spaceSm
                                                    implicitHeight: parent.height

                                                    Rectangle {
                                                        anchors.centerIn: parent
                                                        width: 2
                                                        height: 36
                                                        radius: 1
                                                        color: (SplitHandle.hovered || SplitHandle.pressed) ? win.theme.lineBright : "transparent"
                                                    }
                                                }

                                                // Left: Files Table
                                                Rectangle {
                                                    SplitView.fillWidth: true
                                                    SplitView.preferredWidth: Math.round(parent.width * 0.56)
                                                    SplitView.minimumWidth: 320
                                                    color: win.theme.ground
                                                    radius: win.theme.rMd
                                                    clip: true

                                                    ColumnLayout {
                                                        anchors.fill: parent
                                                        anchors.margins: win.theme.spaceXs
                                                        spacing: win.theme.spaceXs

                                                        // Table Header
                                                        Item {
                                                            Layout.fillWidth: true
                                                            Layout.preferredHeight: 28

                                                            RowLayout {
                                                                anchors.fill: parent
                                                                anchors.leftMargin: win.theme.spaceSm
                                                                anchors.rightMargin: win.theme.spaceSm
                                                                spacing: win.theme.spaceSm

                                                                Text {
                                                                    text: win.t("val_col_file", "File / Project")
                                                                    font.family: win.theme.fontSans
                                                                    font.pixelSize: win.theme.tMicro
                                                                    font.weight: Font.Bold
                                                                    color: win.theme.paperFaint
                                                                    Layout.fillWidth: true
                                                                }

                                                                Text {
                                                                    text: win.t("val_col_po", "PO")
                                                                    font.family: win.theme.fontSans
                                                                    font.pixelSize: win.theme.tMicro
                                                                    font.weight: Font.Bold
                                                                    color: win.theme.paperFaint
                                                                    Layout.preferredWidth: 68
                                                                }

                                                                Text {
                                                                    text: win.t("val_col_verdict", "Verdict")
                                                                    font.family: win.theme.fontSans
                                                                    font.pixelSize: win.theme.tMicro
                                                                    font.weight: Font.Bold
                                                                    color: win.theme.paperFaint
                                                                    Layout.preferredWidth: 126
                                                                }

                                                                Text {
                                                                    text: win.t("val_col_blockers", "Blockers")
                                                                    font.family: win.theme.fontSans
                                                                    font.pixelSize: win.theme.tMicro
                                                                    font.weight: Font.Bold
                                                                    color: win.theme.paperFaint
                                                                    Layout.preferredWidth: 78
                                                                    horizontalAlignment: Text.AlignRight
                                                                }
                                                            }
                                                        }

                                                        // Table Rows ListView
                                                        ListView {
                                                            id: auditListView
                                                            Layout.fillWidth: true
                                                            Layout.fillHeight: true
                                                            clip: true
                                                            model: auditPageView.filteredItems
                                                            currentIndex: auditPageView.selectedIndex
                                                            boundsBehavior: Flickable.StopAtBounds

                                                            ScrollBar.vertical: ThemedScrollBar {
                                                                id: auditListScroll
                                                            }

                                                            delegate: Rectangle {
                                                                id: auditRowItem
                                                                required property var modelData
                                                                required property int index
                                                                readonly property int rowIdx: index
                                                                readonly property var rowData: modelData
                                                                readonly property bool isSelected: auditPageView.selectedIndex === index

                                                                width: Math.max(0, auditListView.width - (auditListScroll.visible ? 10 : 0))
                                                                height: 40
                                                                radius: win.theme.rSm
                                                                color: isSelected
                                                                    ? win.theme.aquaWash
                                                                    : (rowHover.hovered ? win.theme.hover : "transparent")

                                                                HoverHandler { id: rowHover }

                                                                MouseArea {
                                                                    anchors.fill: parent
                                                                    cursorShape: Qt.PointingHandCursor
                                                                    onClicked: auditPageView.selectedIndex = auditRowItem.rowIdx
                                                                }

                                                                RowLayout {
                                                                    anchors.fill: parent
                                                                    anchors.leftMargin: win.theme.spaceSm
                                                                    anchors.rightMargin: win.theme.spaceSm
                                                                    spacing: win.theme.spaceSm

                                                                    ColumnLayout {
                                                                        Layout.fillWidth: true
                                                                        Layout.minimumWidth: 0
                                                                        spacing: 1

                                                                        Text {
                                                                            text: auditRowItem.rowData.filename || ""
                                                                            font.family: win.theme.fontMono
                                                                            font.pixelSize: win.theme.tSmall
                                                                            font.weight: auditRowItem.isSelected ? Font.Bold : Font.DemiBold
                                                                            color: auditRowItem.isSelected ? win.theme.aqua : win.theme.paper
                                                                            elide: Text.ElideMiddle
                                                                            Layout.fillWidth: true
                                                                        }

                                                                        Text {
                                                                            visible: Boolean(auditRowItem.rowData.projectName)
                                                                            text: auditRowItem.rowData.projectName || ""
                                                                            font.family: win.theme.fontSans
                                                                            font.pixelSize: win.theme.tMicro
                                                                            color: win.theme.paperFaint
                                                                            elide: Text.ElideRight
                                                                            Layout.fillWidth: true
                                                                        }
                                                                    }

                                                                    Text {
                                                                        text: (auditRowItem.rowData.po && auditRowItem.rowData.po.length > 0)
                                                                            ? auditRowItem.rowData.po
                                                                            : "–"
                                                                        font.family: win.theme.fontMono
                                                                        font.pixelSize: win.theme.tMicro
                                                                        color: (auditRowItem.rowData.po && auditRowItem.rowData.po.length > 0)
                                                                            ? win.theme.paperDim
                                                                            : win.theme.paperFaint
                                                                        elide: Text.ElideRight
                                                                        Layout.preferredWidth: 68
                                                                    }

                                                                    ColumnLayout {
                                                                        Layout.preferredWidth: 126
                                                                        spacing: 1

                                                                        Text {
                                                                            text: auditRowItem.rowData.verdictLabel || ""
                                                                            font.family: win.theme.fontMono
                                                                            font.pixelSize: win.theme.tSmall
                                                                            font.weight: Font.Bold
                                                                            color: auditRowItem.rowData.verdict === "VALID"
                                                                                ? win.theme.ok
                                                                                : (auditRowItem.rowData.verdict === "REQUIRE_UPDATE" ? win.theme.flag : win.theme.fail)
                                                                            elide: Text.ElideRight
                                                                            Layout.fillWidth: true
                                                                        }

                                                                        Text {
                                                                            visible: Boolean(auditRowItem.rowData.needsMetadataUpdate)
                                                                            text: win.t("val_metadata_note_short", "Needs metadata/PO")
                                                                            font.family: win.theme.fontSans
                                                                            font.pixelSize: win.theme.tMicro
                                                                            font.weight: Font.DemiBold
                                                                            color: win.theme.flag
                                                                            elide: Text.ElideRight
                                                                            Layout.fillWidth: true
                                                                        }

                                                                        Text {
                                                                            visible: !Boolean(auditRowItem.rowData.needsMetadataUpdate)
                                                                                && Boolean(auditRowItem.rowData.folderAnomalies && auditRowItem.rowData.folderAnomalies.length > 0)
                                                                            text: win.t("val_folder_anomaly_badge", "{n} anomaly folder(s)")
                                                                                .replace("{n}", auditRowItem.rowData.folderAnomalies ? auditRowItem.rowData.folderAnomalies.length : 0)
                                                                            font.family: win.theme.fontSans
                                                                            font.pixelSize: win.theme.tMicro
                                                                            font.weight: Font.DemiBold
                                                                            color: win.theme.flag
                                                                            elide: Text.ElideRight
                                                                            Layout.fillWidth: true
                                                                        }
                                                                    }

                                                                    Text {
                                                                        text: auditRowItem.rowData.fixed && (auditRowItem.rowData.previousBlocking !== undefined && auditRowItem.rowData.previousBlocking !== null)
                                                                            ? String(auditRowItem.rowData.previousBlocking) + " → " + String(auditRowItem.rowData.blockingCount || 0)
                                                                            : String(auditRowItem.rowData.blockingCount || 0)
                                                                        font.family: win.theme.fontMono
                                                                        font.pixelSize: win.theme.tSmall
                                                                        color: (auditRowItem.rowData.blockingCount || 0) > 0
                                                                            ? win.theme.fail
                                                                            : (auditRowItem.rowData.fixed ? win.theme.ok : win.theme.paperFaint)
                                                                        Layout.preferredWidth: 78
                                                                        horizontalAlignment: Text.AlignRight
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }

                                                // Right: Detail & Manual Preview Inspector
                                                Rectangle {
                                                    SplitView.fillWidth: true
                                                    SplitView.preferredWidth: Math.round(parent.width * 0.44)
                                                    SplitView.minimumWidth: 280
                                                    color: win.theme.ground
                                                    radius: win.theme.rMd
                                                    clip: true

                                                    ColumnLayout {
                                                        anchors.fill: parent
                                                        anchors.margins: win.theme.spaceMd
                                                        spacing: win.theme.spaceSm

                                                        Text {
                                                            visible: !auditPageView.selectedItem
                                                            text: win.t("val_select_hint", "Select a file on the left to inspect issues and solutions")
                                                            font.family: win.theme.fontSans
                                                            font.pixelSize: win.theme.tSmall
                                                            color: win.theme.paperFaint
                                                            Layout.alignment: Qt.AlignCenter
                                                        }

                                                        ColumnLayout {
                                                            visible: Boolean(auditPageView.selectedItem)
                                                            Layout.fillWidth: true
                                                            Layout.fillHeight: true
                                                            spacing: win.theme.spaceSm

                                                            Text {
                                                                text: auditPageView.selectedItem ? (auditPageView.selectedItem.filename || "") : ""
                                                                font.family: win.theme.fontMono
                                                                font.pixelSize: win.theme.tMed
                                                                font.weight: Font.Bold
                                                                color: win.theme.paper
                                                                wrapMode: Text.WrapAnywhere
                                                                Layout.fillWidth: true
                                                            }

                                                            RowLayout {
                                                                Layout.fillWidth: true
                                                                spacing: win.theme.spaceSm

                                                                Text {
                                                                    text: auditPageView.selectedItem ? (auditPageView.selectedItem.verdictLabel || "") : ""
                                                                    font.family: win.theme.fontMono
                                                                    font.pixelSize: win.theme.tBase
                                                                    font.weight: Font.Bold
                                                                    color: (auditPageView.selectedItem && auditPageView.selectedItem.verdict === "VALID")
                                                                        ? win.theme.ok
                                                                        : ((auditPageView.selectedItem && auditPageView.selectedItem.verdict === "REQUIRE_UPDATE")
                                                                            ? win.theme.flag
                                                                            : win.theme.fail)
                                                                }

                                                                Text {
                                                                    visible: Boolean(auditPageView.selectedItem && auditPageView.selectedItem.fixed)
                                                                    text: win.t("val_fixed_badge", "({prev} → Fixed)")
                                                                        .replace("{prev}", auditPageView.selectedItem ? (auditPageView.selectedItem.previousVerdict || "") : "")
                                                                    font.family: win.theme.fontSans
                                                                    font.pixelSize: win.theme.tSmall
                                                                    color: win.theme.aqua
                                                                }

                                                                Item { Layout.fillWidth: true }

                                                                Text {
                                                                    visible: Boolean(auditPageView.selectedItem && (auditPageView.selectedItem.totalItems || 0) > 0)
                                                                    text: win.t("val_items_label", "{n} items")
                                                                        .replace("{n}", auditPageView.selectedItem ? (auditPageView.selectedItem.totalItems || 0) : 0)
                                                                    font.family: win.theme.fontMono
                                                                    font.pixelSize: win.theme.tMicro
                                                                    color: win.theme.paperFaint
                                                                }

                                                                Text {
                                                                    text: win.t("val_blockers_label", "{n} blocker(s)")
                                                                        .replace("{n}", auditPageView.selectedItem ? (auditPageView.selectedItem.blockingCount || 0) : 0)
                                                                    font.family: win.theme.fontMono
                                                                    font.pixelSize: win.theme.tSmall
                                                                    color: (auditPageView.selectedItem && (auditPageView.selectedItem.blockingCount || 0) > 0)
                                                                        ? win.theme.fail
                                                                        : win.theme.ok
                                                                }
                                                            }

                                                            Rectangle {
                                                                visible: Boolean(auditPageView.selectedItem && auditPageView.selectedItem.needsMetadataUpdate)
                                                                Layout.fillWidth: true
                                                                implicitHeight: metaNoteLbl.implicitHeight + win.theme.spaceSm * 2
                                                                radius: win.theme.rSm
                                                                color: win.theme.withAlpha(win.theme.flag, 0.14)

                                                                Text {
                                                                    id: metaNoteLbl
                                                                    anchors.fill: parent
                                                                    anchors.margins: win.theme.spaceSm
                                                                    text: win.t("val_metadata_note_full", "Note: Structure is valid, but PO / project metadata needs updating.")
                                                                    font.family: win.theme.fontSans
                                                                    font.pixelSize: win.theme.tSmall
                                                                    font.weight: Font.DemiBold
                                                                    color: win.theme.flag
                                                                    wrapMode: Text.WordWrap
                                                                }
                                                            }

                                                            ColumnLayout {
                                                                Layout.fillWidth: true
                                                                spacing: 2

                                                                Text {
                                                                    visible: Boolean(auditPageView.selectedItem && auditPageView.selectedItem.projectName)
                                                                    text: win.t("val_project_label", "Project: {project}")
                                                                        .replace("{project}", auditPageView.selectedItem ? (auditPageView.selectedItem.projectName || "") : "")
                                                                    font.family: win.theme.fontSans
                                                                    font.pixelSize: win.theme.tMicro
                                                                    color: win.theme.paperDim
                                                                    wrapMode: Text.WordWrap
                                                                    Layout.fillWidth: true
                                                                }

                                                                RowLayout {
                                                                    Layout.fillWidth: true
                                                                    spacing: win.theme.spaceMd

                                                                    Text {
                                                                        text: win.t("val_po_label", "PO: {po}")
                                                                            .replace("{po}", (auditPageView.selectedItem && auditPageView.selectedItem.po) ? auditPageView.selectedItem.po : "–")
                                                                        font.family: win.theme.fontMono
                                                                        font.pixelSize: win.theme.tMicro
                                                                        color: win.theme.paperDim
                                                                    }

                                                                    Text {
                                                                        visible: Boolean(auditPageView.selectedItem && auditPageView.selectedItem.statusEngine)
                                                                        text: win.t("val_status_label", "Engine: {status}")
                                                                            .replace("{status}", auditPageView.selectedItem ? (auditPageView.selectedItem.statusEngine || "") : "")
                                                                        font.family: win.theme.fontMono
                                                                        font.pixelSize: win.theme.tMicro
                                                                        color: win.theme.paperFaint
                                                                    }
                                                                }

                                                                Text {
                                                                    text: win.t("val_breakdown_label", "Hierarchy: {h} · Cable/Core: {c} · Style/Data: {s} · Metadata: {m}")
                                                                        .replace("{h}", auditPageView.selectedItem ? (auditPageView.selectedItem.hierarchyCount || 0) : 0)
                                                                        .replace("{c}", auditPageView.selectedItem ? (auditPageView.selectedItem.cableCount || 0) : 0)
                                                                        .replace("{s}", auditPageView.selectedItem ? (auditPageView.selectedItem.styleOrDataCount || 0) : 0)
                                                                        .replace("{m}", auditPageView.selectedItem ? (auditPageView.selectedItem.metadataCount || 0) : 0)
                                                                    font.family: win.theme.fontMono
                                                                    font.pixelSize: win.theme.tMicro
                                                                    color: win.theme.paperFaint
                                                                    wrapMode: Text.WordWrap
                                                                    Layout.fillWidth: true
                                                                }
                                                            }

                                                            Rectangle {
                                                                visible: Boolean(auditPageView.selectedItem && auditPageView.selectedItem.folderAnomalies && auditPageView.selectedItem.folderAnomalies.length > 0)
                                                                Layout.fillWidth: true
                                                                implicitHeight: Math.min(130, anomalyCol.implicitHeight + win.theme.spaceSm * 2)
                                                                radius: win.theme.rSm
                                                                color: win.theme.withAlpha(win.theme.flag, 0.12)
                                                                clip: true

                                                                Flickable {
                                                                    anchors.fill: parent
                                                                    anchors.margins: win.theme.spaceSm
                                                                    contentWidth: width
                                                                    contentHeight: anomalyCol.implicitHeight
                                                                    clip: true
                                                                    boundsBehavior: Flickable.StopAtBounds

                                                                    ColumnLayout {
                                                                        id: anomalyCol
                                                                        width: parent.width
                                                                        spacing: 3

                                                                        Text {
                                                                            text: win.t("val_folder_anomaly_title", "Folder Anomalies (REVIEW / Non-standard):")
                                                                                + " (" + (auditPageView.selectedItem && auditPageView.selectedItem.folderAnomalies ? auditPageView.selectedItem.folderAnomalies.length : 0) + ")"
                                                                            font.family: win.theme.fontSans
                                                                            font.pixelSize: win.theme.tMicro
                                                                            font.weight: Font.Bold
                                                                            color: win.theme.flag
                                                                            Layout.fillWidth: true
                                                                        }

                                                                        Repeater {
                                                                            model: auditPageView.selectedItem ? (auditPageView.selectedItem.folderAnomalies || []) : []

                                                                            delegate: RowLayout {
                                                                                required property var modelData
                                                                                Layout.fillWidth: true
                                                                                spacing: win.theme.spaceSm

                                                                                Text {
                                                                                    text: modelData.path || modelData.name || ""
                                                                                    font.family: win.theme.fontMono
                                                                                    font.pixelSize: win.theme.tMicro
                                                                                    font.weight: Font.DemiBold
                                                                                    color: win.theme.paper
                                                                                    elide: Text.ElideMiddle
                                                                                    Layout.fillWidth: true
                                                                                    Layout.minimumWidth: 0
                                                                                }

                                                                                Text {
                                                                                    text: (modelData.reason || "") + " · " + String(modelData.itemCount || 0)
                                                                                    font.family: win.theme.fontMono
                                                                                    font.pixelSize: win.theme.tMicro
                                                                                    color: win.theme.flag
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }

                                                            Text {
                                                                text: win.t("val_issues_title", "Issues & Solutions:")
                                                                font.family: win.theme.fontSans
                                                                font.pixelSize: win.theme.tSmall
                                                                font.weight: Font.Bold
                                                                color: win.theme.paperDim
                                                                Layout.topMargin: win.theme.spaceXs
                                                            }

                                                            Rectangle {
                                                                Layout.fillWidth: true
                                                                Layout.fillHeight: true
                                                                color: win.theme.surface
                                                                radius: win.theme.rSm
                                                                clip: true

                                                                ListView {
                                                                    id: issueSamplesList
                                                                    anchors.fill: parent
                                                                    anchors.margins: win.theme.spaceSm
                                                                    clip: true
                                                                    model: auditPageView.selectedItem ? (auditPageView.selectedItem.issueSamples || []) : []
                                                                    spacing: win.theme.spaceSm
                                                                    boundsBehavior: Flickable.StopAtBounds

                                                                    ScrollBar.vertical: ThemedScrollBar {
                                                                        id: issueSamplesScroll
                                                                    }

                                                                    delegate: Rectangle {
                                                                        id: issueRow
                                                                        required property string modelData
                                                                        required property int index
                                                                        readonly property int colonIdx: modelData.indexOf(":")
                                                                        readonly property bool hasSplit: colonIdx > 0 && colonIdx < 48
                                                                        readonly property string headText: hasSplit ? modelData.slice(0, colonIdx).trim() : ""
                                                                        readonly property string restText: hasSplit ? modelData.slice(colonIdx + 1).trim() : modelData
                                                                        readonly property int arrowIdx: {
                                                                            const a = restText.indexOf("→");
                                                                            if (a >= 0) return a;
                                                                            return restText.indexOf("->");
                                                                        }
                                                                        readonly property string bodyText: arrowIdx >= 0 ? restText.slice(0, arrowIdx).trim() : restText
                                                                        readonly property string followText: arrowIdx >= 0
                                                                            ? restText.slice(arrowIdx + (restText.indexOf("→") === arrowIdx ? 1 : 2)).trim()
                                                                            : ""
                                                                        readonly property bool isSoft: {
                                                                            const u = modelData.toUpperCase();
                                                                            return u.indexOf("HOMEPASS") >= 0 || u.indexOf("METADATA") >= 0 || u.indexOf("PO ") >= 0;
                                                                        }
                                                                        readonly property color accentColor: isSoft ? win.theme.flag : win.theme.fail

                                                                        width: Math.max(0, issueSamplesList.width - (issueSamplesScroll.visible ? 10 : 0))
                                                                        height: issueContentCol.implicitHeight + win.theme.spaceSm * 2
                                                                        radius: win.theme.rSm
                                                                        color: win.theme.ground

                                                                        Rectangle {
                                                                            anchors.left: parent.left
                                                                            anchors.top: parent.top
                                                                            anchors.bottom: parent.bottom
                                                                            anchors.topMargin: 4
                                                                            anchors.bottomMargin: 4
                                                                            width: 3
                                                                            radius: 1.5
                                                                            color: issueRow.accentColor
                                                                        }

                                                                        ColumnLayout {
                                                                            id: issueContentCol
                                                                            anchors.left: parent.left
                                                                            anchors.right: parent.right
                                                                            anchors.top: parent.top
                                                                            anchors.leftMargin: win.theme.spaceMd
                                                                            anchors.rightMargin: win.theme.spaceSm
                                                                            anchors.topMargin: win.theme.spaceSm
                                                                            spacing: 3

                                                                            Text {
                                                                                visible: issueRow.headText.length > 0
                                                                                text: issueRow.headText
                                                                                font.family: win.theme.fontSans
                                                                                font.pixelSize: win.theme.tMicro
                                                                                font.weight: Font.Bold
                                                                                color: issueRow.accentColor
                                                                                wrapMode: Text.WordWrap
                                                                                Layout.fillWidth: true
                                                                            }

                                                                            Text {
                                                                                text: issueRow.bodyText
                                                                                font.family: win.theme.fontSans
                                                                                font.pixelSize: win.theme.tSmall
                                                                                font.weight: issueRow.headText.length > 0 ? Font.Normal : Font.Medium
                                                                                color: win.theme.paper
                                                                                wrapMode: Text.WordWrap
                                                                                Layout.fillWidth: true
                                                                            }

                                                                            Text {
                                                                                visible: issueRow.followText.length > 0
                                                                                text: "→ " + issueRow.followText
                                                                                font.family: win.theme.fontSans
                                                                                font.pixelSize: win.theme.tSmall
                                                                                font.weight: Font.DemiBold
                                                                                color: win.theme.aqua
                                                                                wrapMode: Text.WordWrap
                                                                                Layout.fillWidth: true
                                                                            }
                                                                        }
                                                                    }

                                                                    Text {
                                                                        visible: (!auditPageView.selectedItem || !auditPageView.selectedItem.issueSamples || auditPageView.selectedItem.issueSamples.length === 0)
                                                                        anchors.centerIn: parent
                                                                        text: win.t("audit_no_issues", "No blocking issues found.")
                                                                        font.family: win.theme.fontSans
                                                                        font.pixelSize: win.theme.tSmall
                                                                        color: win.theme.paperFaint
                                                                    }
                                                                }
                                                            }

                                                            RowLayout {
                                                                Layout.fillWidth: true
                                                                spacing: win.theme.spaceSm

                                                                SoftButton {
                                                                    visible: Boolean(auditPageView.selectedItem && (auditPageView.selectedItem.verdict === "INVALID" || (auditPageView.selectedItem.blockingCount || 0) > 0))
                                                                    text: win.st.fixAllRunning
                                                                        ? win.t("btn_fixing", "Fixing…")
                                                                        : win.t("btn_fix_single", "Fix File")
                                                                    disabled: win.isBusy || Boolean(win.st.fixAllRunning) || Boolean(win.st.auditRunning)
                                                                    onClicked: {
                                                                        if (auditPageView.selectedItem && auditPageView.selectedItem.path) {
                                                                            win.requestFixAction(
                                                                                "runFixSingle",
                                                                                { path: auditPageView.selectedItem.path },
                                                                                Boolean(auditPageView.selectedItem.fixed)
                                                                            );
                                                                        }
                                                                    }
                                                                }

                                                                SoftButton {
                                                                    text: win.t("btn_open_file", "Open File")
                                                                    onClicked: {
                                                                        if (auditPageView.selectedItem && auditPageView.selectedItem.path) {
                                                                            win.api.openLocalPath(auditPageView.selectedItem.path);
                                                                        }
                                                                    }
                                                                }

                                                                GhostButton {
                                                                    text: win.t("btn_reveal_file", "Open Folder")
                                                                    onClicked: {
                                                                        if (auditPageView.selectedItem && auditPageView.selectedItem.path) {
                                                                            win.api.revealLocalPath(auditPageView.selectedItem.path);
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                        // Collapsible Log Drawer
                        Rectangle {
                            id: logDrawer
                            SplitView.fillWidth: true
                            SplitView.minimumHeight: 40
                            SplitView.maximumHeight: win.logExpanded ? 16777215 : 40
                            SplitView.preferredHeight: win.logExpanded
                                ? Math.max(210, Math.round(workSplit.height * 0.42))
                                : 40
                            color: win.theme.surface
                            radius: win.theme.rLg
                            clip: true

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.margins: win.theme.spaceXs
                                spacing: win.theme.spaceXs

                                // Clickable 32px _LogHeader
                                Rectangle {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: win.theme.rowH
                                    radius: win.theme.rMd
                                    color: logHeadHover.hovered ? win.theme.hover : "transparent"

                                    HoverHandler {
                                        id: logHeadHover
                                    }

                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: {
                                            win.logExpanded = !win.logExpanded;
                                            if (win.logExpanded && logList.count > 0) {
                                                Qt.callLater(function() {
                                                    if (logList.count > 0) {
                                                        logList.positionViewAtEnd();
                                                    }
                                                });
                                            }
                                        }
                                    }

                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: win.theme.spaceMd
                                        anchors.rightMargin: win.theme.spaceSm
                                        spacing: win.theme.spaceSm

                                        LogChevron {
                                            Layout.preferredWidth: 10
                                            Layout.preferredHeight: 10
                                            open: win.logExpanded
                                        }

                                        Text {
                                            text: win.t("sec_log", "LOG")
                                            font.family: win.theme.fontSans
                                            font.pixelSize: win.theme.tSmall
                                            font.weight: Font.Bold
                                            color: win.theme.paperDim
                                        }

                                        Text {
                                            visible: logModel.count > 0
                                            text: String(logModel.count)
                                            font.family: win.theme.fontMono
                                            font.pixelSize: win.theme.tMicro
                                            color: win.theme.paperFaint
                                        }

                                        Text {
                                            id: logPreviewLbl
                                            visible: !win.logExpanded && win.lastLogPreview.length > 0
                                            text: win.lastLogPreview
                                            font.family: win.theme.fontMono
                                            font.pixelSize: win.theme.tMicro
                                            color: win.theme.paperFaint
                                            elide: Text.ElideRight
                                            Layout.fillWidth: true
                                            Layout.minimumWidth: 0
                                        }

                                        Item {
                                            Layout.fillWidth: !logPreviewLbl.visible
                                        }

                                        GhostButton {
                                            visible: logModel.count > 0
                                            text: win.t("clear", "Clear")
                                            onClicked: win.api.dispatch("clearLog", {})
                                        }
                                    }

                                    ThemedToolTip {
                                        visible: logHeadHover.hovered
                                        text: win.logExpanded
                                            ? win.t("log_collapse", "Collapse log")
                                            : win.t("log_expand", "Expand log")
                                    }
                                }

                                // Expanded Console
                                Rectangle {
                                    visible: win.logExpanded
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    color: win.theme.sunk
                                    radius: win.theme.rMd
                                    clip: true

                                    ListView {
                                        id: logList
                                        anchors.fill: parent
                                        anchors.leftMargin: win.theme.spaceLg
                                        anchors.rightMargin: win.theme.spaceLg
                                        anchors.topMargin: win.theme.spaceMd
                                        anchors.bottomMargin: win.theme.spaceMd
                                        clip: true
                                        model: logModel
                                        boundsBehavior: Flickable.StopAtBounds

                                        ScrollBar.vertical: ThemedScrollBar {
                                            id: logScroll
                                        }

                                        delegate: Text {
                                            required property string line
                                            width: Math.max(0, logList.width - (logScroll.visible ? 10 : 0))
                                            text: line
                                            font.family: win.theme.fontMono
                                            font.pixelSize: win.theme.tMicro
                                            wrapMode: Text.WrapAnywhere
                                            color: {
                                                if (line.indexOf("== ") === 0 || line.indexOf("[engine]") === 0) return win.theme.aqua;
                                                if (line.indexOf("ERROR") === 0 || line.indexOf("failed") === 0) return win.theme.fail;
                                                if (line.indexOf("done.") === 0 || line.indexOf("summary :") === 0) return win.theme.ok;
                                                return win.theme.paperDim;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Transient Toast Banner
                Rectangle {
                    visible: win.toastText.length > 0
                    anchors.bottom: parent.bottom
                    anchors.right: parent.right
                    anchors.margins: 20
                    width: Math.min(toastLbl.implicitWidth + 24, 460)
                    height: toastLbl.implicitHeight + 16
                    radius: win.theme.rMd
                    color: win.toastError ? win.theme.failWash : win.theme.surface
                    border.width: 1
                    border.color: win.toastError ? win.theme.fail : win.theme.aqua

                    Text {
                        id: toastLbl
                        anchors.centerIn: parent
                        width: parent.width - 24
                        text: win.toastText
                        font.family: win.theme.fontSans
                        font.pixelSize: win.theme.tSmall
                        color: win.toastError ? win.theme.fail : win.theme.paper
                        wrapMode: Text.WordWrap
                    }
                }
            }
        }
    }

    // ═══════════════════════════════════════════════════ Modal Dialogs ══

    ThemedDialog {
        id: renameDialog
        width: 390
        property string side: "input"
        property string targetPath: ""
        property string oldName: ""
        title: win.t("rename_title", "Rename")

        function openFor(s, p, nm) {
            side = s;
            targetPath = p;
            oldName = nm;
            open();
        }

        onAboutToShow: {
            renameField.text = renameDialog.oldName;
            renameField.selectAll();
            renameField.forceActiveFocus();
        }
        onAccepted: {
            win.api.dispatch("renameEntry", {
                side: renameDialog.side,
                path: renameDialog.targetPath,
                newName: renameField.text
            });
        }

        ColumnLayout {
            width: parent.width
            spacing: win.theme.spaceSm

            Text {
                text: win.t("rename_prompt", "New name for {name}:").replace("{name}", renameDialog.oldName)
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tBase
                color: win.theme.paperDim
                wrapMode: Text.WordWrap
                Layout.fillWidth: true
            }

            ThemedTextField {
                id: renameField
                Layout.fillWidth: true
                onAccepted: {
                    if (text.trim().length > 0) {
                        renameDialog.accept();
                    }
                }
            }
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.t("cancel", "Cancel")
                    role: "normal"
                    onClicked: renameDialog.reject()
                }

                ThemedDialogButton {
                    text: win.t("ok", "OK")
                    role: "primary"
                    disabled: renameField.text.trim().length === 0
                    onClicked: renameDialog.accept()
                }
            }
        }
    }

    ThemedDialog {
        id: moveDialog
        width: 390
        property string side: "input"
        property string targetPath: ""
        property string targetName: ""
        property var folders: []
        property string chosen: "(root)"
        title: win.t("move_title", "Move {name} to folder").replace("{name}", moveDialog.targetName)

        function openFor(s, p, nm, flds) {
            side = s;
            targetPath = p;
            targetName = nm;
            folders = flds || [];
            chosen = "(root)";
            open();
        }

        onAccepted: {
            win.api.dispatch("moveEntry", {
                side: moveDialog.side,
                path: moveDialog.targetPath,
                targetFolder: moveDialog.chosen
            });
        }

        Rectangle {
            width: parent.width
            height: 200
            radius: win.theme.rMd
            color: win.theme.sunk
            clip: true

            ListView {
                id: moveList
                anchors.fill: parent
                anchors.margins: win.theme.spaceXs
                clip: true
                model: ["(root)"].concat(moveDialog.folders)
                boundsBehavior: Flickable.StopAtBounds

                ScrollBar.vertical: ThemedScrollBar {
                    id: moveScroll
                }

                delegate: Rectangle {
                    id: moveDelegate
                    required property string modelData
                    readonly property bool selected: moveDialog.chosen === modelData

                    width: Math.max(0, moveList.width - (moveScroll.visible ? 10 : 0))
                    height: 32
                    radius: win.theme.rSm
                    color: selected
                        ? win.theme.aquaWash
                        : (moveRowHover.hovered ? win.theme.hover : "transparent")

                    HoverHandler {
                        id: moveRowHover
                    }

                    Text {
                        anchors.fill: parent
                        anchors.leftMargin: win.theme.spaceMd
                        anchors.rightMargin: win.theme.spaceMd
                        verticalAlignment: Text.AlignVCenter
                        elide: Text.ElideMiddle
                        text: moveDelegate.modelData
                        font.family: win.theme.fontMono
                        font.pixelSize: win.theme.tSmall
                        font.weight: moveDelegate.selected ? Font.DemiBold : Font.Normal
                        color: moveDelegate.selected ? win.theme.aqua : win.theme.paper
                    }

                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: moveDialog.chosen = moveDelegate.modelData
                        onDoubleClicked: {
                            moveDialog.chosen = moveDelegate.modelData;
                            moveDialog.accept();
                        }
                    }
                }
            }
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.t("cancel", "Cancel")
                    role: "normal"
                    onClicked: moveDialog.reject()
                }

                ThemedDialogButton {
                    text: win.t("ok", "OK")
                    role: "primary"
                    onClicked: moveDialog.accept()
                }
            }
        }
    }

    ThemedDialog {
        id: confirmDialog
        width: 420
        property string kind: "delete"
        property string side: "input"
        property string targetPath: ""
        property string targetName: ""
        property bool isDir: false
        property int count: 0

        function openConfirm(k, s, p, nm, d, cnt) {
            kind = k;
            side = s;
            targetPath = p;
            targetName = nm;
            isDir = d;
            count = cnt;
            open();
        }

        title: confirmDialog.kind === "clearAll"
            ? win.t("ctx_clear_all", "Clear All…").replace(/…$/, "")
            : win.t("delete_title", "Delete {name}?").replace("{name}", confirmDialog.targetName)

        onAccepted: {
            if (confirmDialog.kind === "clearAll") {
                win.api.dispatch("clearFolder", { side: confirmDialog.side });
            } else {
                win.api.dispatch("deleteEntry", { side: confirmDialog.side, path: confirmDialog.targetPath });
            }
        }

        Text {
            width: parent.width
            wrapMode: Text.WordWrap
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            color: win.theme.paperDim
            text: confirmDialog.kind === "clearAll"
                ? win.t("clear_all_text", "Permanently delete all {n} item(s) in {folder}?")
                    .replace("{n}", confirmDialog.count)
                    .replace("{folder}", confirmDialog.targetName)
                : (confirmDialog.isDir
                    ? win.t("delete_folder_text", "Permanently delete folder \"{name}\" and its contents ({n} item(s))?")
                        .replace("{name}", confirmDialog.targetName)
                        .replace("{n}", confirmDialog.count)
                    : win.t("delete_file_text", "Permanently delete \"{name}\"?")
                        .replace("{name}", confirmDialog.targetName))
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.t("cancel", "Cancel")
                    role: "normal"
                    onClicked: confirmDialog.reject()
                }

                ThemedDialogButton {
                    text: confirmDialog.kind === "clearAll"
                        ? win.t("clear", "Clear")
                        : win.t("ctx_delete", "Delete…").replace(/…$/, "")
                    role: "danger"
                    onClicked: confirmDialog.accept()
                }
            }
        }
    }

    ThemedDialog {
        id: openFileDialog
        width: 400
        property string targetPath: ""
        property string targetName: ""
        title: win.t("open_confirm_title", "Open File?")

        function ask(path, name) {
            targetPath = path || "";
            targetName = name || "";
            open();
        }

        onAccepted: {
            if (openFileDialog.targetPath.length > 0) {
                win.api.openLocalPath(openFileDialog.targetPath);
            }
        }

        Text {
            width: parent.width
            wrapMode: Text.WordWrap
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            color: win.theme.paperDim
            text: win.t("open_confirm_text", "Open \"{name}\" in the default application?")
                .replace("{name}", openFileDialog.targetName)
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.t("cancel", "Cancel")
                    role: "normal"
                    onClicked: openFileDialog.reject()
                }

                ThemedDialogButton {
                    text: win.t("ctx_open", "Open")
                    role: "primary"
                    onClicked: openFileDialog.accept()
                }
            }
        }
    }

    ThemedDialog {
        id: promptDialog
        width: 470
        title: win.pendingPrompt.title || ""

        Text {
            width: parent.width
            wrapMode: Text.WordWrap
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            color: win.theme.paperDim
            text: win.pendingPrompt.text || ""
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.pendingPrompt.type === "askAudit"
                        ? win.t("audit_ask_btn_dismiss", "Dismiss")
                        : win.t("cancel", "Cancel")
                    role: "normal"
                    onClicked: promptDialog.close()
                }

                ThemedDialogButton {
                    visible: win.pendingPrompt.type === "askAudit"
                    text: win.t("audit_ask_btn_now", "Audit Now")
                    role: "primary"
                    onClicked: {
                        promptDialog.close();
                        win.api.dispatch("startAudit", {});
                    }
                }

                ThemedDialogButton {
                    visible: win.pendingPrompt.type === "resume"
                    text: win.t("resume_btn_discard", "Discard")
                    role: "normal"
                    onClicked: {
                        promptDialog.close();
                        win.api.dispatch("confirmRun", { resumePrevious: false, clearOutput: false });
                    }
                }

                ThemedDialogButton {
                    visible: win.pendingPrompt.type === "resume"
                    text: win.t("resume_btn_resume", "Resume")
                    role: "primary"
                    onClicked: {
                        promptDialog.close();
                        win.api.dispatch("confirmRun", { resumePrevious: true, clearOutput: false });
                    }
                }

                ThemedDialogButton {
                    visible: win.pendingPrompt.type === "stray"
                    text: win.t("stray_btn_delete", "Erase and start over")
                    role: "danger"
                    onClicked: {
                        promptDialog.close();
                        win.api.dispatch("confirmRun", { resumePrevious: false, clearOutput: false });
                    }
                }

                ThemedDialogButton {
                    visible: win.pendingPrompt.type === "outputClear"
                    text: win.t("output_btn_clear", "Clear output")
                    role: "danger"
                    onClicked: {
                        promptDialog.close();
                        win.api.dispatch("confirmRun", {
                            resumePrevious: Boolean(win.pendingPrompt.resumePrevious),
                            clearOutput: true
                        });
                    }
                }

                ThemedDialogButton {
                    visible: win.pendingPrompt.type === "outputClear"
                    text: win.t("output_btn_overwrite", "Overwrite")
                    role: "primary"
                    onClicked: {
                        promptDialog.close();
                        win.api.dispatch("confirmRun", {
                            resumePrevious: Boolean(win.pendingPrompt.resumePrevious),
                            clearOutput: false
                        });
                    }
                }
            }
        }
    }

    ThemedDialog {
        id: aboutDialog
        width: 470
        title: win.t("about_title", "About GeoFlow")

        Text {
            width: parent.width
            wrapMode: Text.WordWrap
            textFormat: Text.RichText
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            color: win.theme.paperDim
            text: "<b style='color:" + win.theme.paper + ";'>"
                + win.t("about_name", "GeoFlow %s — KMZ Organizer & Autoformer").replace("%s", "2.0.0")
                + "</b>"
                + win.t("about_text", "")
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.t("ok", "OK")
                    role: "primary"
                    onClicked: aboutDialog.accept()
                }
            }
        }
    }

    ThemedDialog {
        id: workspaceDialog
        width: 480
        title: win.t("workspace_title", "GeoFlow workspace")

        Text {
            width: parent.width
            wrapMode: Text.WordWrap
            textFormat: Text.RichText
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            color: win.theme.paperDim
            text: win.t("workspace_text", "")
                + "<p><code>" + (win.st.inputDir || "") + "</code><br><code>"
                + (win.st.outputDir || "") + "</code></p>"
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.t("ok", "OK")
                    role: "primary"
                    onClicked: workspaceDialog.accept()
                }
            }
        }
    }

    ThemedDialog {
        id: metadataDialog
        width: 620
        title: win.t("meta_dialog_title", "Confirm Metadata Columns (PO & Vendor)")
        property string filePath: ""
        property string fileName: ""
        property var sheets: []
        property string selectedSheet: ""
        property var headers: []
        property var sampleRows: []
        property int totalRows: 0
        property int selFdtCol: 0
        property int selPoCol: -1
        property int selVendorCol: -1
        property bool syncing: false

        function syncFromPreview(prev) {
            syncing = true;
            filePath = prev.path || "";
            fileName = prev.filename || "";
            sheets = prev.sheets || [];
            selectedSheet = prev.selectedSheet || "";
            headers = prev.headers || [];
            sampleRows = prev.sampleRows || [];
            totalRows = prev.totalDataRows || 0;
            selFdtCol = (prev.detectedFdtCol !== undefined && prev.detectedFdtCol >= 0) ? prev.detectedFdtCol : 0;
            selPoCol = (prev.detectedPoCol !== undefined) ? prev.detectedPoCol : -1;
            selVendorCol = (prev.detectedVendorCol !== undefined) ? prev.detectedVendorCol : -1;
            syncing = false;
        }

        function cellAt(row, colIdx) {
            if (!row || colIdx < 0 || colIdx >= row.length) return "–";
            const v = (row[colIdx] || "").trim();
            return v.length > 0 ? v : "–";
        }

        onRejected: win.api.dispatch("dismissMetadataPreview", {})

        ColumnLayout {
            width: parent.width
            spacing: win.theme.spaceMd

            Text {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tSmall
                color: win.theme.paperDim
                text: win.t("meta_dialog_sub", "Auto-detected columns from {file} ({rows} rows). Confirm or re-select if needed:")
                    .replace("{file}", metadataDialog.fileName)
                    .replace("{rows}", metadataDialog.totalRows)
            }

            RowLayout {
                visible: metadataDialog.sheets.length > 1
                Layout.fillWidth: true
                spacing: win.theme.spaceSm

                Text {
                    text: win.t("meta_sheet_label", "Sheet:")
                    font.family: win.theme.fontSans
                    font.pixelSize: win.theme.tSmall
                    font.weight: Font.DemiBold
                    color: win.theme.paperDim
                }

                ComboBox {
                    id: sheetCombo
                    Layout.fillWidth: true
                    model: metadataDialog.sheets
                    currentIndex: Math.max(0, metadataDialog.sheets.indexOf(metadataDialog.selectedSheet))
                    onActivated: function(idx) {
                        if (!metadataDialog.syncing && idx >= 0 && idx < metadataDialog.sheets.length) {
                            win.api.dispatch("inspectMetadata", {
                                path: metadataDialog.filePath,
                                sheet: metadataDialog.sheets[idx]
                            });
                        }
                    }
                }
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 3
                columnSpacing: win.theme.spaceSm
                rowSpacing: win.theme.spaceXs

                Text {
                    text: win.t("meta_col_fdt", "FDT Column")
                    font.family: win.theme.fontSans
                    font.pixelSize: win.theme.tMicro
                    font.weight: Font.Bold
                    color: win.theme.aqua
                }
                Text {
                    text: win.t("meta_col_po", "PO Number Column")
                    font.family: win.theme.fontSans
                    font.pixelSize: win.theme.tMicro
                    font.weight: Font.Bold
                    color: win.theme.paperDim
                }
                Text {
                    text: win.t("meta_col_vendor", "Vendor Name Column")
                    font.family: win.theme.fontSans
                    font.pixelSize: win.theme.tMicro
                    font.weight: Font.Bold
                    color: win.theme.paperDim
                }

                ComboBox {
                    Layout.fillWidth: true
                    model: metadataDialog.headers
                    currentIndex: Math.max(0, Math.min(metadataDialog.selFdtCol, metadataDialog.headers.length - 1))
                    onActivated: function(idx) { metadataDialog.selFdtCol = idx; }
                }

                ComboBox {
                    Layout.fillWidth: true
                    model: [win.t("meta_col_none", "(None)")].concat(metadataDialog.headers)
                    currentIndex: metadataDialog.selPoCol >= 0 ? (metadataDialog.selPoCol + 1) : 0
                    onActivated: function(idx) { metadataDialog.selPoCol = idx - 1; }
                }

                ComboBox {
                    Layout.fillWidth: true
                    model: [win.t("meta_col_none", "(None)")].concat(metadataDialog.headers)
                    currentIndex: metadataDialog.selVendorCol >= 0 ? (metadataDialog.selVendorCol + 1) : 0
                    onActivated: function(idx) { metadataDialog.selVendorCol = idx - 1; }
                }
            }

            Text {
                text: win.t("meta_preview_title", "Preview (first rows):")
                font.family: win.theme.fontSans
                font.pixelSize: win.theme.tMicro
                font.weight: Font.Bold
                color: win.theme.paperFaint
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: Math.max(96, previewCol.implicitHeight + win.theme.spaceSm * 2)
                radius: win.theme.rSm
                color: win.theme.sunk
                clip: true

                ColumnLayout {
                    id: previewCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: win.theme.spaceSm
                    spacing: 4

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: win.theme.spaceSm

                        Text {
                            text: "FDT"
                            font.family: win.theme.fontMono
                            font.pixelSize: win.theme.tMicro
                            font.weight: Font.Bold
                            color: win.theme.aqua
                            Layout.preferredWidth: 160
                        }
                        Text {
                            text: "PO NUMBER"
                            font.family: win.theme.fontMono
                            font.pixelSize: win.theme.tMicro
                            font.weight: Font.Bold
                            color: win.theme.paperFaint
                            Layout.preferredWidth: 160
                        }
                        Text {
                            text: "VENDOR"
                            font.family: win.theme.fontMono
                            font.pixelSize: win.theme.tMicro
                            font.weight: Font.Bold
                            color: win.theme.paperFaint
                            Layout.fillWidth: true
                        }
                    }

                    Repeater {
                        model: metadataDialog.sampleRows

                        delegate: RowLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: win.theme.spaceSm

                            Text {
                                text: metadataDialog.cellAt(modelData, metadataDialog.selFdtCol)
                                font.family: win.theme.fontMono
                                font.pixelSize: win.theme.tMicro
                                color: win.theme.paper
                                elide: Text.ElideRight
                                Layout.preferredWidth: 160
                            }
                            Text {
                                text: metadataDialog.cellAt(modelData, metadataDialog.selPoCol)
                                font.family: win.theme.fontMono
                                font.pixelSize: win.theme.tMicro
                                color: win.theme.paperDim
                                elide: Text.ElideRight
                                Layout.preferredWidth: 160
                            }
                            Text {
                                text: metadataDialog.cellAt(modelData, metadataDialog.selVendorCol)
                                font.family: win.theme.fontSans
                                font.pixelSize: win.theme.tMicro
                                color: win.theme.paperDim
                                elide: Text.ElideRight
                                Layout.fillWidth: true
                            }
                        }
                    }
                }
            }
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                GhostButton {
                    text: win.t("meta_btn_template", "Example XLSX")
                    onClicked: win.api.dispatch("openMetadataTemplate", {})
                }

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.t("cancel", "Cancel")
                    role: "normal"
                    onClicked: {
                        metadataDialog.close();
                        win.api.dispatch("dismissMetadataPreview", {});
                    }
                }

                ThemedDialogButton {
                    text: win.t("meta_btn_apply", "Confirm & Apply")
                    role: "primary"
                    disabled: metadataDialog.headers.length === 0 || metadataDialog.selFdtCol < 0
                    onClicked: {
                        win.api.dispatch("applyMetadata", {
                            path: metadataDialog.filePath,
                            sheet: metadataDialog.selectedSheet,
                            fdtCol: metadataDialog.selFdtCol,
                            poCol: metadataDialog.selPoCol,
                            vendorCol: metadataDialog.selVendorCol
                        });
                    }
                }
            }
        }
    }

    ThemedDialog {
        id: fixRepeatDialog
        width: 460
        title: win.t("fix_repeat_warn_title", "Run Fix All again?")
        property string pendingCmd: ""
        property var pendingArgs: ({})

        function ask(cmd, args) {
            pendingCmd = cmd;
            pendingArgs = args || ({});
            open();
        }

        Text {
            width: parent.width
            wrapMode: Text.WordWrap
            font.family: win.theme.fontSans
            font.pixelSize: win.theme.tBase
            color: win.theme.paperDim
            text: win.t("fix_repeat_warn_text", "Fix All has already been run on this output. Running Fix All repeatedly on already-fixed KMZ files may corrupt or degrade the output structure. Re-run Standardization from Input/ first if you want a clean pass.\n\nProceed anyway?")
        }

        footer: Item {
            implicitHeight: 54

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: win.theme.spaceLg
                anchors.rightMargin: win.theme.spaceLg
                anchors.bottomMargin: win.theme.spaceMd
                spacing: win.theme.spaceSm

                Item {
                    Layout.fillWidth: true
                }

                ThemedDialogButton {
                    text: win.t("cancel", "Cancel")
                    role: "normal"
                    onClicked: fixRepeatDialog.reject()
                }

                ThemedDialogButton {
                    text: win.t("fix_repeat_warn_proceed", "Proceed Anyway")
                    role: "danger"
                    onClicked: {
                        const cmd = fixRepeatDialog.pendingCmd;
                        const args = fixRepeatDialog.pendingArgs;
                        fixRepeatDialog.accept();
                        if (cmd && cmd.length > 0) {
                            win.api.dispatch(cmd, args);
                        }
                    }
                }
            }
        }
    }
}
