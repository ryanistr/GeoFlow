import QtQuick

QtObject {
    id: root
    property string mode: "dark"
    readonly property bool isLight: mode === "light"
    property string resolvedFontSans: "sans-serif"
    property string resolvedFontMono: "monospace"

    function _toColor(c) {
        return (typeof c === "string") ? Qt.color(c) : c;
    }

    function mixColor(a, b, t) {
        var ca = _toColor(a);
        var cb = _toColor(b);
        var k = Math.min(Math.max(Number(t), 0.0), 1.0);
        return Qt.rgba(
            ca.r + (cb.r - ca.r) * k,
            ca.g + (cb.g - ca.g) * k,
            ca.b + (cb.b - ca.b) * k,
            ca.a + (cb.a - ca.a) * k
        );
    }

    function withAlpha(c, alpha) {
        var col = _toColor(c);
        var a = Math.min(Math.max(Number(alpha), 0.0), 1.0);
        return Qt.rgba(col.r, col.g, col.b, a);
    }

    // ------------------------------------------------------------------ type
    readonly property string fontSans: resolvedFontSans
    readonly property string fontMono: resolvedFontMono

    readonly property int tMicro: 11
    readonly property int tSmall: 12
    readonly property int tBase: 13
    readonly property int tMed: 15
    readonly property int tLarge: 18

    // --------------------------------------------------------- spacing (4px grid)
    readonly property int spaceXs: 4
    readonly property int spaceSm: 8
    readonly property int spaceMd: 12
    readonly property int spaceLg: 16
    readonly property int spaceXl: 24
    readonly property int space2xl: 32

    // ---------------------------------------------------------------- radii
    readonly property int rSm: 6
    readonly property int rMd: 8
    readonly property int rLg: 12

    // --------------------------------------------------------------- metrics
    readonly property int railW: 340
    readonly property int rowH: 32
    readonly property int controlH: 36
    readonly property int actionH: 44
    readonly property int actionW: 148
    readonly property int iconBtn: 28

    // -------------------------------------------------------------- palettes
    // Surfaces, deepest to most raised
    readonly property color sunk: isLight ? "#F7F9FB" : "#050E13"
    readonly property color ground: isLight ? "#F1F4F7" : "#071117"
    readonly property color rail: isLight ? "#E7ECF0" : "#0B1A21"
    readonly property color surface: isLight ? "#FFFFFF" : "#0F2129"
    readonly property color hover: isLight
        ? Qt.rgba(16 / 255, 48 / 255, 64 / 255, 14 / 255)
        : Qt.rgba(150 / 255, 220 / 255, 235 / 255, 16 / 255)
    readonly property color press: isLight
        ? Qt.rgba(16 / 255, 48 / 255, 64 / 255, 26 / 255)
        : Qt.rgba(150 / 255, 220 / 255, 235 / 255, 28 / 255)

    // Functional strokes only (focus, popups, dashed drop edge, scrollbars)
    readonly property color line: isLight ? "#DCE3E9" : "#17303A"
    readonly property color lineBright: isLight ? "#BCC8D0" : "#284956"

    // Text
    readonly property color paper: isLight ? "#14202A" : "#E6F1F4"
    readonly property color paperDim: isLight ? "#465A65" : "#9AB0B7"
    readonly property color paperFaint: isLight ? "#5F7079" : "#6E8E98"

    // Accent (OM3/OM4 aqua)
    readonly property color aqua: isLight ? "#0A7F8A" : "#36D7E3"
    readonly property color aquaHover: isLight ? "#0B8E9A" : "#62E2EB"
    readonly property color aquaPress: isLight ? "#086A73" : "#1BA8B3"
    readonly property color aquaWash: isLight ? "#DDF1F3" : "#0E3039"
    readonly property color inkOnAqua: isLight ? "#FFFFFF" : "#04161C"

    // Switches
    readonly property color switchOff: isLight ? "#C3CED6" : "#28434E"
    readonly property color knobOff: isLight ? "#FFFFFF" : "#9AB0B7"
    readonly property color knobOn: isLight ? "#FFFFFF" : "#04161C"

    // TIA-598 strand order, stage 1..4
    readonly property color strand1: isLight ? "#2E6FE0" : "#4D8BFF"
    readonly property color strand2: isLight ? "#CC6A14" : "#FF9542"
    readonly property color strand3: isLight ? "#1D9B4D" : "#3ACB70"
    readonly property color strand4: isLight ? "#9E6838" : "#CF9262"
    readonly property color inkOnStrand: isLight ? "#FFFFFF" : "#04161C"

    // Semantic
    readonly property color flag: isLight ? "#9A6A08" : "#FFC53D"
    readonly property color fail: isLight ? "#C8382E" : "#FF6B5E"
    readonly property color failWash: isLight ? "#FBE9E7" : "#2F1613"
    readonly property color ok: isLight ? "#1D9B4D" : "#3ACB70"

    function strandColor(stageNum) {
        if (stageNum === 1) return strand1;
        if (stageNum === 2) return strand2;
        if (stageNum === 3) return strand3;
        return strand4;
    }
}
