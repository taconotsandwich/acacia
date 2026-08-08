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

// The palette stays monochrome except for error and warning text. Those colours
// carry real severity meaning in Log and Debugger rows and must remain distinct
// from ordinary and dim text.
pub const WINDOW_BG: Rgba8 = Rgba8::new(0x05, 0x05, 0x05, 0xff);
pub const PANEL_BG: Rgba8 = Rgba8::new(0x0a, 0x0a, 0x0a, 0xff);
pub const HEADER_BG: Rgba8 = Rgba8::new(0x11, 0x11, 0x11, 0xff);
pub const STATUS_BG: Rgba8 = Rgba8::new(0x08, 0x08, 0x08, 0xff);
// The popup surface is darker than any panel so overlays float above them.
pub const POPUP_BG: Rgba8 = Rgba8::new(0x07, 0x07, 0x07, 0xff);
pub const BORDER: Rgba8 = Rgba8::new(0x34, 0x34, 0x34, 0xff);
pub const SOFT_BORDER: Rgba8 = Rgba8::new(0x20, 0x20, 0x20, 0xff);
pub const LOUD_BORDER: Rgba8 = Rgba8::new(0x50, 0x50, 0x50, 0xff);
pub const FIELD_BG: Rgba8 = Rgba8::new(0x0c, 0x0c, 0x0c, 0xff);
// Idle flat controls use a barely visible white wash.
pub const CONTROL_IDLE_BG: Rgba8 = Rgba8::new(0xff, 0xff, 0xff, 0x0a);
pub const TEXT: Rgba8 = Rgba8::new(0xee, 0xee, 0xee, 0xff);
pub const DIM_TEXT: Rgba8 = Rgba8::new(0x9a, 0x9a, 0x9a, 0xff);
pub const ACCENT: Rgba8 = Rgba8::new(0xff, 0xff, 0xff, 0xff);
// Selected rows and active or pressed controls share this fill.
pub const SELECTION_BG: Rgba8 = Rgba8::new(0x2b, 0x2b, 0x2b, 0xff);
// This matches SOFT_BORDER by coincidence, not intent. The dim fill and
// hairline border remain separate semantic tokens.
pub const SELECTION_BG_DIM: Rgba8 = Rgba8::new(0x20, 0x20, 0x20, 0xff);
pub const HOVER_BG: Rgba8 = Rgba8::new(0x18, 0x18, 0x18, 0xff);
pub const ERROR_TEXT: Rgba8 = Rgba8::new(0xff, 0x6b, 0x6b, 0xff);
pub const WARN_TEXT: Rgba8 = Rgba8::new(0xe8, 0xb3, 0x39, 0xff);
pub const DROP_HIGHLIGHT: Rgba8 = Rgba8::new(0xff, 0xff, 0xff, 0x22);

// Shared geometry for the approved editor widget system.
pub const PANEL_RADIUS: f32 = 2.0;
pub const CONTROL_RADIUS: f32 = 2.0;

pub const MENU_HEIGHT: f32 = 30.0;
// Item-row heights inside dropdown menus and combo-box lists.
pub const MENU_ROW_HEIGHT: f32 = 24.0;
pub const COMBO_ROW_HEIGHT: f32 = 24.0;
// A shared height keeps all panel header strips aligned across the dock.
pub const TOOLBAR_HEIGHT: f32 = 26.0;
pub const STATUS_HEIGHT: f32 = 20.0;
pub const ROW_HEIGHT: f32 = 20.0;
pub const FIELD_HEIGHT: f32 = 22.0;
// Inner horizontal text inset of flat text fields.
pub const FIELD_PAD_H: f32 = 3.0;
pub const ICON_BUTTON_SIZE: f32 = 24.0;
pub const TAB_HEIGHT: f32 = 26.0;
pub const TAB_WIDTH: f32 = 120.0;
pub const ICON_SIZE: f32 = 16.0;
// Compact glyph size for dense secondary icons and field affordances.
pub const ICON_SIZE_SM: f32 = 12.0;
pub const SPLITTER_HIT_SIZE: f32 = 12.0;
pub const HIERARCHY_WIDTH: f32 = 240.0;
pub const INSPECTOR_WIDTH: f32 = 360.0;
pub const BOTTOM_HEIGHT: f32 = 220.0;

pub const UI_FONT: &str = "JetBrains Mono";

// Caption is for dim sub-labels and badges, body for most panel text, and label
// for control and row names.
pub const FONT_CAPTION: f32 = 10.0;
pub const FONT_BODY: f32 = 11.0;
pub const FONT_LABEL: f32 = 12.0;

// Spacing scale for gaps between siblings in a row or column.
pub const SPACING_TIGHT: f32 = 4.0;
pub const SPACING_NORM: f32 = 6.0;
pub const SPACING_LOOSE: f32 = 8.0;

// The leading content inset aligns the first glyph of every panel with the dock
// tabs. Deeper tree and inspector indentation is added on top of this value.
pub const CONTENT_INSET: f32 = 8.0;

// Section titles begin one step to the right of the leading content inset so a
// fold chevron can occupy the gutter without shifting the title column.
pub const TEXT_COLUMN: f32 = CONTENT_INSET + 10.0;

// Header and toolbar strip insets.
pub const PANEL_PAD_H: f32 = 6.0;
pub const PANEL_PAD_V: f32 = 2.0;

// List-row inset and one tree-depth indentation step.
pub const ROW_PAD_H: f32 = 6.0;
pub const INDENT_STEP: f32 = 12.0;

// Inline chip padding and status-bar horizontal inset.
pub const CHIP_PAD_H: f32 = 10.0;
pub const CHIP_PAD_V: f32 = 4.0;
pub const STATUS_PAD_H: f32 = 8.0;

// JetBrains Mono glyph metrics sit a pixel low, so adjacent centred icons and
// text are nudged upward.
pub const BASELINE_NUDGE: f32 = -1.0;

// The compact inspector control height is distinct from the standalone field
// height.
pub const INSPECTOR_FIELD_HEIGHT: f32 = 20.0;
pub const INSPECTOR_ROW_HEIGHT: f32 = 26.0;
pub const INSPECTOR_HEADER_HEIGHT: f32 = 26.0;
pub const INSPECTOR_UI_ELEMENT_HEIGHT: f32 = 24.0;
// A stacked row puts its label on a separate line above the value.
pub const INSPECTOR_STACKED_HEIGHT: f32 = 44.0;
// Asset metadata adds Type, Labels and State, and path below the header.
pub const INSPECTOR_ASSET_META_HEIGHT: f32 = 66.0;
pub const INSPECTOR_BADGE_HEIGHT: f32 = 16.0;

// Timeline and animation rows share this height.
pub const LANE_HEIGHT: f32 = 32.0;

// The asset list row accommodates an 18-pixel thumbnail.
pub const ASSET_GRID_ROW_HEIGHT: f32 = 24.0;
pub const ASSET_TILE_W: f32 = 88.0;
pub const ASSET_TILE_PREVIEW: f32 = 56.0;
// The fixed caption block is 6 + 4 + 18 + 6 - 8 = 26 pixels. This accounts for
// padding and spacing already present in the tile height, leaving no clip or slack.
pub const ASSET_TILE_CAPTION_BLOCK: f32 = 26.0;
pub const ASSET_LIST_THUMB_SIZE: f32 = 18.0;

pub const COLOR_TOKENS: [(&str, Rgba8); 19] = [
    ("window-bg", WINDOW_BG),
    ("panel-bg", PANEL_BG),
    ("header-bg", HEADER_BG),
    ("status-bg", STATUS_BG),
    ("popup-bg", POPUP_BG),
    ("border", BORDER),
    ("soft-border", SOFT_BORDER),
    ("loud-border", LOUD_BORDER),
    ("field-bg", FIELD_BG),
    ("control-idle-bg", CONTROL_IDLE_BG),
    ("text", TEXT),
    ("dim-text", DIM_TEXT),
    ("accent", ACCENT),
    ("selection-bg", SELECTION_BG),
    ("selection-bg-dim", SELECTION_BG_DIM),
    ("hover-bg", HOVER_BG),
    ("error-text", ERROR_TEXT),
    ("warn-text", WARN_TEXT),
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
