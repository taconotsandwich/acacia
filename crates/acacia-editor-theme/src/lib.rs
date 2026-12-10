#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rgba8 {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl Rgba8 {
    pub const fn new(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }
}

/// Borderless obsidian and graphite palette shared across every panel and
/// launcher surface. Hierarchy comes from stepped surface luminance and
/// subtle shadow separation rather than rectangle outlines; chromatic accents
/// (cobalt, cyan-violet, warm brass, and semantic status colors) remain
/// intentional and restrained.
pub const WINDOW_BG: Rgba8 = Rgba8::new(0x0d, 0x0e, 0x12, 0xff);
pub const PANEL_BG: Rgba8 = Rgba8::new(0x1a, 0x1b, 0x22, 0xff);
pub const SUBPANEL_BG: Rgba8 = Rgba8::new(0x23, 0x25, 0x2e, 0xff);
pub const HEADER_BG: Rgba8 = Rgba8::new(0x21, 0x23, 0x2b, 0xff);
pub const STATUS_BG: Rgba8 = Rgba8::new(0x0d, 0x0e, 0x12, 0xff);
/// Popup/overlay surface, elevated above panels with drop shadow separation.
pub const POPUP_BG: Rgba8 = Rgba8::new(0x22, 0x24, 0x2d, 0xff);
pub const BORDER: Rgba8 = Rgba8::new(0x08, 0x08, 0x0c, 0xff);
pub const SOFT_BORDER: Rgba8 = Rgba8::new(0x2a, 0x2c, 0x36, 0xff);
pub const LOUD_BORDER: Rgba8 = Rgba8::new(0x42, 0x45, 0x54, 0xff);
pub const FIELD_BG: Rgba8 = Rgba8::new(0x13, 0x14, 0x1a, 0xff);
/// Idle, hover, and active fills for raised non-prominent controls.
pub const CONTROL_IDLE_BG: Rgba8 = Rgba8::new(0x2f, 0x32, 0x3e, 0xff);
pub const RAISED_HOVER_BG: Rgba8 = Rgba8::new(0x39, 0x3d, 0x4b, 0xff);
pub const RAISED_ACTIVE_BG: Rgba8 = Rgba8::new(0x44, 0x49, 0x59, 0xff);
pub const TEXT: Rgba8 = Rgba8::new(0xec, 0xec, 0xf2, 0xff);
pub const DIM_TEXT: Rgba8 = Rgba8::new(0xa8, 0xa5, 0xb2, 0xff);
pub const FAINT_TEXT: Rgba8 = Rgba8::new(0x6f, 0x6c, 0x7a, 0xff);
pub const ACCENT: Rgba8 = Rgba8::new(0x6e, 0x94, 0xcc, 0xff);
pub const ACCENT_CYAN: Rgba8 = Rgba8::new(0x8a, 0xb8, 0xec, 0xff);
pub const ACCENT_VIOLET: Rgba8 = Rgba8::new(0xa4, 0x80, 0xdc, 0xff);
pub const ACCENT_GOLD: Rgba8 = Rgba8::new(0xe0, 0xc0, 0x90, 0xff);
/// Shared by selected rows and active list/tree items.
pub const SELECTION_BG: Rgba8 = Rgba8::new(0x2b, 0x33, 0x44, 0xff);
/// Dim selection fill for unfocused selection scopes.
pub const SELECTION_BG_DIM: Rgba8 = Rgba8::new(0x21, 0x27, 0x36, 0xff);
pub const HOVER_BG: Rgba8 = Rgba8::new(0x28, 0x2a, 0x35, 0xff);
pub const OK_TEXT: Rgba8 = Rgba8::new(0x4c, 0xc3, 0x8a, 0xff);
pub const ERROR_TEXT: Rgba8 = Rgba8::new(0xff, 0x63, 0x69, 0xff);
pub const WARN_TEXT: Rgba8 = Rgba8::new(0xff, 0x8f, 0x40, 0xff);
pub const INFO_TEXT: Rgba8 = Rgba8::new(0x5e, 0xb1, 0xff, 0xff);
pub const DROP_HIGHLIGHT: Rgba8 = Rgba8::new(0x8a, 0xb8, 0xec, 0xff);

/// Shared geometry for the borderless rounded-rectangle widget system.
pub const PANEL_RADIUS: f32 = 8.0;
pub const CONTROL_RADIUS: f32 = 4.0;

pub const MENU_HEIGHT: f32 = 36.0;
/// Item-row heights inside dropdown menus and combo-box lists.
pub const MENU_ROW_HEIGHT: f32 = 24.0;
pub const COMBO_ROW_HEIGHT: f32 = 24.0;
/// Shared height for the panel header strips (Assets / Game View / Log /
/// Debugger / Tasks / Hierarchy / Profiler), so they line up across the dock.
pub const TOOLBAR_HEIGHT: f32 = 26.0;
pub const STATUS_HEIGHT: f32 = 22.0;
pub const ROW_HEIGHT: f32 = 20.0;
pub const FIELD_HEIGHT: f32 = 22.0;
/// Inner horizontal text inset of flat text fields.
pub const FIELD_PAD_H: f32 = 3.0;
pub const ICON_BUTTON_SIZE: f32 = 24.0;
pub const TAB_HEIGHT: f32 = 28.0;
pub const TAB_WIDTH: f32 = 120.0;
pub const ICON_SIZE: f32 = 16.0;
/// Compact glyph size for dense secondary icons: dropdown/disclosure chevrons,
/// list-row status badges, search-field hints, and trailing field affordances.
pub const ICON_SIZE_SM: f32 = 12.0;
pub const SPLITTER_HIT_SIZE: f32 = 12.0;
pub const HIERARCHY_WIDTH: f32 = 240.0;
pub const INSPECTOR_WIDTH: f32 = 360.0;
pub const BOTTOM_HEIGHT: f32 = 220.0;

pub const UI_FONT: &str = "JetBrains Mono";

/// Typography scale. Caption for dim sub-labels and badges, body for most
/// panel text, label for control/row names.
pub const FONT_CAPTION: f32 = 10.0;
pub const FONT_BODY: f32 = 11.0;
pub const FONT_LABEL: f32 = 12.0;

/// Spacing scale for gaps between siblings in a row/column.
pub const SPACING_TIGHT: f32 = 4.0;
pub const SPACING_NORM: f32 = 6.0;
pub const SPACING_LOOSE: f32 = 8.0;

/// Shared leading content inset: the distance from a panel's (or tab strip's)
/// left border to its first glyph/icon. One constant so every panel's first
/// column lines up at the same 8px — matching the dock tab strip, the most
/// visible surface. Applied as the leading inset on tab strips, panel headers,
/// list rows, and the inspector's absolute-x leading offsets; deeper tree
/// indents add `depth * indent-step` on top, and inspector indent levels add
/// their delta on top, so relative offsets between levels are preserved.
pub const CONTENT_INSET: f32 = 8.0;

/// Inspector section-title column: section-header titles begin here, one step
/// right of the leading content inset so the fold chevron sits in the gutter
/// to its left. Section titles own this column; the field-row labels beneath
/// a section do NOT nest under it — they hug the row's leading edge at a small
/// 6px inset symmetric with the value area's 6px trailing inset.
/// One constant so section titles stay on the same x
/// regardless of whether the section carries an enable checkbox.
pub const TEXT_COLUMN: f32 = CONTENT_INSET + 10.0;

/// Header/toolbar strip insets (the dense action strips atop each panel).
pub const PANEL_PAD_H: f32 = 6.0;
pub const PANEL_PAD_V: f32 = 2.0;

/// List-row horizontal inset (folder/log/hierarchy rows).
pub const ROW_PAD_H: f32 = 6.0;
/// One depth step of indentation in a tree row.
pub const INDENT_STEP: f32 = 12.0;

/// Chip/pill padding (inline tags such as component badges).
pub const CHIP_PAD_H: f32 = 10.0;
pub const CHIP_PAD_V: f32 = 4.0;
/// Status-bar horizontal inset.
pub const STATUS_PAD_H: f32 = 8.0;

/// JetBrains Mono icon/text baseline compensation: the glyph metrics sit a
/// pixel low, so centered icons/text next to it get nudged up by this.
pub const BASELINE_NUDGE: f32 = -1.0;

/// Compact inspector control height (distinct from `field-height` used by
/// standalone fields).
pub const INSPECTOR_FIELD_HEIGHT: f32 = 20.0;
pub const INSPECTOR_ROW_HEIGHT: f32 = 26.0;
pub const INSPECTOR_HEADER_HEIGHT: f32 = 26.0;
pub const INSPECTOR_UI_ELEMENT_HEIGHT: f32 = 24.0;
/// Stacked label-above-value row (label on its own line above the value).
pub const INSPECTOR_STACKED_HEIGHT: f32 = 44.0;
/// Asset-target meta block (Type / Labels+State / path) appended under an
/// inspector header.
pub const INSPECTOR_ASSET_META_HEIGHT: f32 = 66.0;
pub const INSPECTOR_BADGE_HEIGHT: f32 = 16.0;

/// Timeline/animation lane row height.
pub const LANE_HEIGHT: f32 = 32.0;

/// Asset list-view row height (holds a 18px thumbnail).
pub const ASSET_GRID_ROW_HEIGHT: f32 = 24.0;
pub const ASSET_TILE_W: f32 = 88.0;
pub const ASSET_TILE_PREVIEW: f32 = 56.0;
/// Fixed single-line caption block below the tile preview: sized to exactly
/// one 18px name row plus the VerticalLayout's 6px top/bottom padding and one
/// 4px spacing gap, minus the (2 * spacing-tight) the tile-h formula already
/// adds — i.e. 6 + 4 + 18 + 6 - 8 = 26px, so tile-h has zero clip and zero slack.
pub const ASSET_TILE_CAPTION_BLOCK: f32 = 26.0;
pub const ASSET_LIST_THUMB_SIZE: f32 = 18.0;

pub const COLOR_TOKENS: [(&str, Rgba8); 28] = [
    ("window-bg", WINDOW_BG),
    ("panel-bg", PANEL_BG),
    ("subpanel-bg", SUBPANEL_BG),
    ("header-bg", HEADER_BG),
    ("status-bg", STATUS_BG),
    ("popup-bg", POPUP_BG),
    ("border", BORDER),
    ("soft-border", SOFT_BORDER),
    ("loud-border", LOUD_BORDER),
    ("field-bg", FIELD_BG),
    ("control-idle-bg", CONTROL_IDLE_BG),
    ("raised-hover-bg", RAISED_HOVER_BG),
    ("raised-active-bg", RAISED_ACTIVE_BG),
    ("text", TEXT),
    ("dim-text", DIM_TEXT),
    ("faint-text", FAINT_TEXT),
    ("accent", ACCENT),
    ("accent-cyan", ACCENT_CYAN),
    ("accent-violet", ACCENT_VIOLET),
    ("accent-gold", ACCENT_GOLD),
    ("selection-bg", SELECTION_BG),
    ("selection-bg-dim", SELECTION_BG_DIM),
    ("hover-bg", HOVER_BG),
    ("ok-text", OK_TEXT),
    ("error-text", ERROR_TEXT),
    ("warn-text", WARN_TEXT),
    ("info-text", INFO_TEXT),
    ("drop-highlight", DROP_HIGHLIGHT),
];

pub const LENGTH_TOKENS: [(&str, f32); 48] = [
    ("panel-radius", PANEL_RADIUS),
    ("control-radius", CONTROL_RADIUS),
    ("menu-height", MENU_HEIGHT),
    ("menu-row-height", MENU_ROW_HEIGHT),
    ("combo-row-height", COMBO_ROW_HEIGHT),
    ("toolbar-height", TOOLBAR_HEIGHT),
    ("status-height", STATUS_HEIGHT),
    ("row-height", ROW_HEIGHT),
    ("field-height", FIELD_HEIGHT),
    ("field-pad-h", FIELD_PAD_H),
    ("icon-button-size", ICON_BUTTON_SIZE),
    ("tab-height", TAB_HEIGHT),
    ("tab-width", TAB_WIDTH),
    ("icon-size", ICON_SIZE),
    ("icon-size-sm", ICON_SIZE_SM),
    ("splitter-hit-size", SPLITTER_HIT_SIZE),
    ("hierarchy-width", HIERARCHY_WIDTH),
    ("inspector-width", INSPECTOR_WIDTH),
    ("bottom-height", BOTTOM_HEIGHT),
    ("font-caption", FONT_CAPTION),
    ("font-body", FONT_BODY),
    ("font-label", FONT_LABEL),
    ("spacing-tight", SPACING_TIGHT),
    ("spacing-norm", SPACING_NORM),
    ("spacing-loose", SPACING_LOOSE),
    ("content-inset", CONTENT_INSET),
    ("text-column", TEXT_COLUMN),
    ("panel-pad-h", PANEL_PAD_H),
    ("panel-pad-v", PANEL_PAD_V),
    ("row-pad-h", ROW_PAD_H),
    ("indent-step", INDENT_STEP),
    ("chip-pad-h", CHIP_PAD_H),
    ("chip-pad-v", CHIP_PAD_V),
    ("status-pad-h", STATUS_PAD_H),
    ("baseline-nudge", BASELINE_NUDGE),
    ("inspector-field-height", INSPECTOR_FIELD_HEIGHT),
    ("inspector-row-height", INSPECTOR_ROW_HEIGHT),
    ("inspector-header-height", INSPECTOR_HEADER_HEIGHT),
    ("inspector-ui-element-height", INSPECTOR_UI_ELEMENT_HEIGHT),
    ("inspector-stacked-height", INSPECTOR_STACKED_HEIGHT),
    ("inspector-asset-meta-height", INSPECTOR_ASSET_META_HEIGHT),
    ("inspector-badge-height", INSPECTOR_BADGE_HEIGHT),
    ("lane-height", LANE_HEIGHT),
    ("asset-grid-row-height", ASSET_GRID_ROW_HEIGHT),
    ("asset-tile-w", ASSET_TILE_W),
    ("asset-tile-preview", ASSET_TILE_PREVIEW),
    ("asset-tile-caption-block", ASSET_TILE_CAPTION_BLOCK),
    ("asset-list-thumb-size", ASSET_LIST_THUMB_SIZE),
];

pub const STRING_TOKENS: [(&str, &str); 1] = [("ui-font", UI_FONT)];

macro_rules! theme_css_literal {
    () => {
        "\
html, body {
    --bg-window: #0d0e12;
    --bg-status: #0d0e12;
    --bg-inset: #13141a;
    --bg-panel: #1a1b22;
    --bg-header: #21232b;
    --bg-overlay: #22242d;
    --bg-subpanel: #23252e;
    --bg-hover: #282a35;
    --bg-selected: #2b3344;
    --bg-selected-dim: #212736;
    --bg-raised: #2f323e;
    --bg-raised-hover: #393d4b;
    --bg-raised-active: #444959;
    --border: #08080c;
    --border-subtle: #2a2c36;
    --border-strong: #424554;
    --text: #ececf2;
    --text-2: #a8a5b2;
    --text-3: #6f6c7a;
    --text-on-accent: #0e1320;
    --text-on-gold: #1c1509;
    --accent: #6e94cc;
    --accent-hover: #82a6da;
    --accent-pressed: #587db5;
    --accent-subtle: rgba(110, 148, 204, 0.22);
    --focus-ring: rgba(110, 148, 204, 0.58);
    --accent-cyan: #8ab8ec;
    --accent-violet: #a480dc;
    --accent-gold: #e0c090;
    --accent-gold-subtle: rgba(224, 192, 144, 0.20);
    --accent-gradient: linear-gradient(135deg, #7ba8e0 0%, #7c92d8 52%, #a480dc 100%);
    --accent-gradient-h: linear-gradient(90deg, #82b0e8 0%, #7c92d8 52%, #a882e0 100%);
    --drop-highlight: #8ab8ec;
    --ok: #4cc38a;
    --warn: #ff8f40;
    --danger: #ff6369;
    --info: #5eb1ff;
    --axis-x: #ff6b6b;
    --axis-y: #7bd88f;
    --axis-z: #6cb6ff;
    --r-xs: 3px;
    --r-sm: 4px;
    --r-md: 6px;
    --r-lg: 8px;
    --r-xl: 10px;
    --r-pill: 999px;
    --shadow-1: 0 2px 6px rgba(0, 0, 0, 0.34);
    --shadow-2: 0 4px 12px rgba(0, 0, 0, 0.44);
    --shadow-3: 0 10px 28px rgba(0, 0, 0, 0.56);
    --font-ui: \"JetBrains Mono\";
    --fs-xs: 10px;
    --fs-sm: 11px;
    --fs-md: 12px;
    --fs-lg: 13px;
    --fs-xl: 16px;
    --scrollbar-thumb: rgba(236, 236, 242, 0.14);
    --scrollbar-track-hover: rgba(255, 255, 255, 0.04);
    --scrollbar-button: rgba(236, 236, 242, 0.08);
    --scrollbar-button-hover: rgba(236, 236, 242, 0.45);
}"
    };
}

/// Canonical CSS custom properties for Acacia editor and launcher documents.
pub const THEME_CSS: &str = theme_css_literal!();

/// Domain-specific package sub-widgets appended to [`PACKAGE_BASE_CSS`]:
/// audio mixer channel strips, MIDI key strips, 3D tilemap palette grids, and
/// UI designer stage canvases.
macro_rules! package_domain_widgets_css_literal {
    () => {
        "
.mixer-split {
    display: grid;
    grid-template-columns: 1fr 330px;
    gap: 8px;
    flex: 1;
    min-height: 0;
}
.channel-rack {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 6px;
    min-height: 0;
}
.channel-strip {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 8px 6px;
    border-radius: var(--r-md);
    background-color: var(--bg-subpanel);
    min-height: 0;
}
.channel-name {
    font-size: var(--fs-caption);
    font-weight: 600;
    color: var(--text);
}
.meter-fader-wrap {
    display: flex;
    align-items: stretch;
    justify-content: center;
    gap: 10px;
    flex: 1;
    width: 100%;
    min-height: 190px;
    padding: 4px 0;
}
.meter-well {
    position: relative;
    width: 10px;
    border-radius: 3px;
    background-color: var(--bg-inset);
    overflow: hidden;
    display: flex;
    align-items: flex-end;
}
.meter-fill {
    width: 100%;
    border-radius: 3px;
    background: linear-gradient(180deg, var(--danger) 0%, var(--warn) 18%, var(--accent-cyan) 48%, var(--ok) 100%);
}
.fader-well {
    position: relative;
    width: 16px;
    border-radius: var(--r-sm);
    background-color: var(--bg-inset);
    display: flex;
    justify-content: center;
}
.fader-slot {
    width: 4px;
    height: 100%;
    border-radius: 2px;
    background-color: rgba(255, 255, 255, 0.06);
}
.fader-cap {
    position: absolute;
    left: -3px;
    right: -3px;
    height: 14px;
    border-radius: var(--r-xs);
    background-color: var(--bg-raised-hover);
    box-shadow: var(--shadow-2);
}
.fader-cap.is-master {
    background: var(--accent-gradient);
}
.midi-keys {
    display: grid;
    grid-template-columns: repeat(14, 1fr);
    gap: 2px;
    height: 44px;
    padding: 3px;
    border-radius: var(--r-sm);
    background-color: var(--bg-inset);
}
.midi-key {
    border-radius: 2px;
    background-color: #272934;
    display: flex;
    align-items: flex-end;
    justify-content: center;
    padding-bottom: 3px;
    font-size: 9px;
    color: var(--text-3);
}
.midi-key.is-mapped {
    background-color: rgba(110, 148, 204, 0.34);
    color: var(--text);
    font-weight: 600;
}
.midi-key.is-root {
    background: var(--accent-gradient);
    color: var(--text-on-accent);
    font-weight: 600;
}
.tile-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
    overflow-y: auto;
    padding: 2px;
}
.tile-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    padding: 8px 6px;
    border-radius: var(--r-sm);
    background-color: var(--bg-subpanel);
    cursor: pointer;
}
.tile-card:hover {
    background-color: var(--bg-raised);
}
.tile-card.is-selected {
    background-color: rgba(110, 148, 204, 0.24);
}
.tile-card.is-selected .tile-label {
    color: var(--accent);
    font-weight: 600;
}
.tile-thumb {
    width: 54px;
    height: 44px;
    border-radius: var(--r-sm);
    background-color: var(--bg-inset);
    display: flex;
    align-items: center;
    justify-content: center;
}
.tile-cube {
    width: 24px;
    height: 24px;
    border-radius: var(--r-xs);
}
.tile-label {
    font-size: 10px;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
}
.ui-stage {
    position: relative;
    height: 360px;
    border-radius: var(--r-md);
    background-color: #101116;
    background-image: radial-gradient(circle, rgba(236, 236, 242, 0.08) 1px, transparent 1px);
    background-size: 16px 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
}
.ui-canvas-frame {
    position: relative;
    width: 540px;
    height: 290px;
    border-radius: var(--r-md);
    background: linear-gradient(180deg, #181921 0%, #13141a 100%);
    box-shadow: var(--shadow-3);
    overflow: hidden;
}
.ui-handle {
    position: absolute;
    width: 7px;
    height: 7px;
    border-radius: 2px;
    background-color: var(--accent-cyan);
    box-shadow: var(--shadow-1);
}
"
    };
}

/// Layout-neutral borderless defaults shared by compiled package editor panels.
pub const PACKAGE_BASE_CSS: &str = concat!(
    theme_css_literal!(),
    "
* { box-sizing: border-box; }
html, body {
    background-color: var(--bg-panel);
    color: var(--text);
    font-family: var(--font-ui);
    font-size: var(--fs-md);
    accent-color: var(--accent);
}
::-acacia-scrollbar {
    width: 14px;
    height: 14px;
    border-radius: 7px;
    background-color: transparent;
}
::-acacia-scrollbar:hover { background-color: var(--scrollbar-track-hover); }
::-acacia-scrollbar-track {
    padding: 16px;
    border-radius: 7px;
    -acacia-scrollbar-track-press: drag;
}
::-acacia-scrollbar-thumb {
    width: 2px;
    height: 2px;
    min-width: 16px;
    min-height: 16px;
    margin: 4px;
    border-radius: 7px;
    background-color: var(--scrollbar-thumb);
}
::-acacia-scrollbar-thumb:hover { width: 6px; height: 6px; }
::-acacia-scrollbar-button {
    width: 8px;
    height: 6px;
    margin: 4px;
    border-radius: 1px;
    -acacia-scrollbar-glyph-radius: 1.474px;
    -acacia-scrollbar-step: 10px;
    color: var(--scrollbar-button);
    opacity: 0;
}
:hover::-acacia-scrollbar-button,
::-acacia-scrollbar-button:hover { opacity: 1; }
::-acacia-scrollbar-button:hover { color: var(--scrollbar-button-hover); }
::-acacia-scrollbar-button:active {
    opacity: 1;
    color: var(--scrollbar-thumb);
    width: 6px;
    height: 4.5px;
}
a[href] { color: var(--accent-cyan); }
hr { border-width: 0; height: 1px; background-color: var(--border-subtle); }
button {
    box-sizing: border-box;
    background-color: var(--bg-raised);
    border-width: 0;
    border-radius: var(--r-sm);
    padding: 2px 8px;
    color: var(--text);
    cursor: pointer;
}
button:hover { background-color: var(--bg-raised-hover); }
button:active { background-color: var(--bg-raised-active); }
button:disabled { opacity: 0.45; cursor: default; }
input, textarea {
    box-sizing: border-box;
    background-color: var(--bg-inset);
    border-width: 0;
    border-radius: var(--r-sm);
    padding: 2px 6px;
    color: var(--text);
    cursor: text;
}
input:disabled, textarea:disabled, select:disabled { opacity: 0.45; cursor: default; }
select {
    box-sizing: border-box;
    background-color: var(--bg-raised);
    border-width: 0;
    border-radius: var(--r-sm);
    padding: 2px 8px;
    color: var(--text);
    cursor: pointer;
}
select:hover { background-color: var(--bg-raised-hover); }
select > menu {
    background-color: var(--bg-overlay);
    border-width: 0;
    border-radius: var(--r-md);
    padding: 4px;
    color: var(--text);
    box-shadow: var(--shadow-3);
}
option {
    height: 22px;
    padding: 0 8px;
    border-radius: var(--r-sm);
    color: var(--text);
}
option:hover { background-color: var(--bg-hover); }
option:checked { background-color: var(--bg-selected); color: var(--text); font-weight: 700; }
input[type=\"checkbox\"], input[type=\"radio\"], input[type=\"range\"] {
    padding: 0;
    border-width: 0;
    background-color: transparent;
    cursor: default;
}
details {
    background-color: var(--bg-subpanel);
    border-radius: var(--r-md);
    padding: 6px 8px;
}
summary { color: var(--text); font-weight: 600; cursor: pointer; }
table { border-radius: var(--r-md); background-color: var(--bg-panel); }
th { background-color: var(--bg-header); color: var(--text-2); font-weight: 600; padding: 4px 8px; }
td { padding: 4px 8px; color: var(--text); }
.subpanel {
    background-color: var(--bg-subpanel);
    border-width: 0;
    border-radius: var(--r-md);
    padding: 10px 12px;
}
.inset-box {
    background-color: var(--bg-inset);
    border-width: 0;
    border-radius: var(--r-md);
    padding: 8px 10px;
}
.chip {
    background-color: var(--bg-raised);
    color: var(--text-2);
    border-width: 0;
    border-radius: var(--r-pill);
    padding: 2px 8px;
}
#audio-doc-panels {
    width: 160px;
    height: 22px;
    flex-shrink: 0;
    padding: 2px 18px 0 8px;
    border-width: 0;
    border-radius: var(--r-sm);
    background-color: var(--bg-raised);
    color: var(--text);
    font-size: 12px;
}
#audio-doc-panels:hover { background-color: var(--bg-raised-hover); }
#audio-doc-panels > menu {
    display: flex;
    flex-direction: column;
    width: 160px;
    max-height: 320px;
    overflow-y: auto;
    padding: 4px;
    border-width: 0;
    border-radius: var(--r-md);
    background-color: var(--bg-overlay);
    color: var(--text);
    box-shadow: var(--shadow-3);
}
.audio-doc-panel {
    height: 22px;
    flex-shrink: 0;
    padding: 0 8px;
    align-content: center;
    border-radius: var(--r-sm);
    font-size: 12px;
}
.audio-doc-panel:hover { background-color: var(--bg-hover); }
.audio-doc-panel:checked { background-color: var(--bg-selected); color: var(--text); font-weight: 700; }
:focus-visible { outline: 2px solid var(--focus-ring); outline-offset: -2px; }
[interestfor] { interest-delay-start: 0s; }
",
    package_domain_widgets_css_literal!(),
);

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
