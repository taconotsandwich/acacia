use std::fmt::Write as _;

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

/// High-contrast palette shared across every panel. Kept monochrome except for
/// error-text/warn-text: those two colors carry real severity meaning (Log and
/// Debugger rows branch on level to pick them) and used to be indistinguishable
/// from ordinary text/dim-text, which made every Warn row - including harmless
/// driver chatter and actionable warnings alike - look identical.
pub const WINDOW_BG: Rgba8 = Rgba8::new(0x05, 0x05, 0x05, 0xff);
pub const PANEL_BG: Rgba8 = Rgba8::new(0x0a, 0x0a, 0x0a, 0xff);
pub const HEADER_BG: Rgba8 = Rgba8::new(0x11, 0x11, 0x11, 0xff);
pub const STATUS_BG: Rgba8 = Rgba8::new(0x08, 0x08, 0x08, 0xff);
/// Popup/overlay surface, darker than any panel so it floats above them.
pub const POPUP_BG: Rgba8 = Rgba8::new(0x07, 0x07, 0x07, 0xff);
pub const BORDER: Rgba8 = Rgba8::new(0x34, 0x34, 0x34, 0xff);
pub const SOFT_BORDER: Rgba8 = Rgba8::new(0x20, 0x20, 0x20, 0xff);
pub const LOUD_BORDER: Rgba8 = Rgba8::new(0x50, 0x50, 0x50, 0xff);
pub const FIELD_BG: Rgba8 = Rgba8::new(0x0c, 0x0c, 0x0c, 0xff);
/// Idle fill for flat (non-prominent) buttons: a barely-there white wash.
pub const CONTROL_IDLE_BG: Rgba8 = Rgba8::new(0xff, 0xff, 0xff, 0x0a);
pub const TEXT: Rgba8 = Rgba8::new(0xee, 0xee, 0xee, 0xff);
pub const DIM_TEXT: Rgba8 = Rgba8::new(0x9a, 0x9a, 0x9a, 0xff);
pub const ACCENT: Rgba8 = Rgba8::new(0xff, 0xff, 0xff, 0xff);
/// Shared by selected rows and active/pressed controls (e.g. the pressed
/// transform-tool buttons in the toolbar segmented group).
pub const SELECTION_BG: Rgba8 = Rgba8::new(0x2b, 0x2b, 0x2b, 0xff);
/// Dim selection fill. Shares its #202020 value with soft-border by
/// coincidence, not intent: distinct roles (dim fill vs hairline border),
/// so the two are deliberately kept as separate tokens.
pub const SELECTION_BG_DIM: Rgba8 = Rgba8::new(0x20, 0x20, 0x20, 0xff);
pub const HOVER_BG: Rgba8 = Rgba8::new(0x18, 0x18, 0x18, 0xff);
pub const ERROR_TEXT: Rgba8 = Rgba8::new(0xff, 0x6b, 0x6b, 0xff);
pub const WARN_TEXT: Rgba8 = Rgba8::new(0xe8, 0xb3, 0x39, 0xff);
pub const DROP_HIGHLIGHT: Rgba8 = Rgba8::new(0xff, 0xff, 0xff, 0x22);

/// Shared geometry for the approved editor widget system.
pub const PANEL_RADIUS: f32 = 2.0;
pub const CONTROL_RADIUS: f32 = 2.0;

pub const MENU_HEIGHT: f32 = 30.0;
/// Item-row heights inside dropdown menus and combo-box lists.
pub const MENU_ROW_HEIGHT: f32 = 24.0;
pub const COMBO_ROW_HEIGHT: f32 = 24.0;
/// Shared height for the panel header strips (Assets / Game View / Log /
/// Debugger / Tasks / Hierarchy / Profiler), so they line up across the dock.
pub const TOOLBAR_HEIGHT: f32 = 26.0;
pub const STATUS_HEIGHT: f32 = 20.0;
pub const ROW_HEIGHT: f32 = 20.0;
pub const FIELD_HEIGHT: f32 = 22.0;
/// Inner horizontal text inset of flat text fields.
pub const FIELD_PAD_H: f32 = 3.0;
pub const ICON_BUTTON_SIZE: f32 = 24.0;
pub const TAB_HEIGHT: f32 = 26.0;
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
/// 6px inset symmetric with the value area's 6px trailing inset (see
/// field_editor.slint). One constant so section titles stay on the same x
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

pub fn slint_tokens_source() -> String {
    assert_tokens_present("color", &COLOR_TOKENS);
    assert_tokens_present("length", &LENGTH_TOKENS);
    assert_tokens_present("string", &STRING_TOKENS);

    let mut source = String::from("export global Theme {\n");
    for &(name, value) in &COLOR_TOKENS {
        assert_valid_token_name(name);
        writeln!(
            source,
            "    out property <color> {name}: #{:02x}{:02x}{:02x}{:02x};",
            value.red, value.green, value.blue, value.alpha
        )
        .expect("writing to a String cannot fail");
    }
    for &(name, value) in &LENGTH_TOKENS {
        assert_valid_token_name(name);
        assert!(
            value.is_finite(),
            "theme length token `{name}` must be finite"
        );
        writeln!(source, "    out property <length> {name}: {value}px;")
            .expect("writing to a String cannot fail");
    }
    for &(name, value) in &STRING_TOKENS {
        assert_valid_token_name(name);
        write!(source, "    out property <string> {name}: \"")
            .expect("writing to a String cannot fail");
        for character in value.chars() {
            match character {
                '\\' => source.push_str("\\\\"),
                '"' => source.push_str("\\\""),
                '\n' => source.push_str("\\n"),
                character if character.is_control() => {
                    panic!("theme string token `{name}` contains an unsupported control character")
                }
                character => source.push(character),
            }
        }
        source.push_str("\";\n");
    }
    source.push_str("}\n");
    source
}

fn assert_tokens_present<T>(kind: &str, tokens: &[T]) {
    assert!(
        !tokens.is_empty(),
        "theme {kind} token array must not be empty"
    );
}

fn assert_valid_token_name(name: &str) {
    let mut characters = name.chars();
    let starts_with_lowercase = characters
        .next()
        .is_some_and(|character| character.is_ascii_lowercase());
    let has_valid_characters = characters.all(|character| {
        character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
    });
    assert!(
        starts_with_lowercase
            && has_valid_characters
            && !name.ends_with('-')
            && !name.contains("--"),
        "malformed Slint theme token name `{name}`"
    );
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{COLOR_TOKENS, CONTENT_INSET, LENGTH_TOKENS, STRING_TOKENS, TEXT_COLUMN};

    fn token_names() -> impl Iterator<Item = &'static str> {
        COLOR_TOKENS
            .iter()
            .map(|(name, _)| *name)
            .chain(LENGTH_TOKENS.iter().map(|(name, _)| *name))
            .chain(STRING_TOKENS.iter().map(|(name, _)| *name))
    }

    #[test]
    fn token_names_are_unique() {
        let mut names = BTreeSet::new();

        for name in token_names() {
            assert!(names.insert(name), "duplicate theme token name `{name}`");
        }
    }

    #[test]
    fn token_names_are_valid_slint_identifiers() {
        for name in token_names() {
            let bytes = name.as_bytes();
            assert!(
                bytes.first().is_some_and(|byte| byte.is_ascii_lowercase()),
                "theme token name must start with an ASCII lowercase letter: `{name}`"
            );
            assert!(
                bytes.iter().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-'
                }),
                "theme token name contains an invalid Slint identifier byte: `{name}`"
            );
            assert!(
                !name.ends_with('-'),
                "theme token name must not end with `-`: `{name}`"
            );
            assert!(
                !name.contains("--"),
                "theme token name must not contain `--`: `{name}`"
            );
        }
    }

    #[test]
    fn token_arrays_are_non_empty() {
        assert!(!COLOR_TOKENS.is_empty());
        assert!(!LENGTH_TOKENS.is_empty());
        assert!(!STRING_TOKENS.is_empty());
    }

    #[test]
    fn text_column_is_derived_from_content_inset() {
        assert_eq!(TEXT_COLUMN, CONTENT_INSET + 10.0);
    }
}
