use std::collections::BTreeSet;

use super::{
    ACCENT, COLOR_TOKENS, CONTENT_INSET, CONTROL_IDLE_BG, CONTROL_RADIUS, DROP_HIGHLIGHT, FIELD_BG, HEADER_BG,
    HOVER_BG, LENGTH_TOKENS, PACKAGE_BASE_CSS, PANEL_BG, PANEL_RADIUS, POPUP_BG, RAISED_ACTIVE_BG, RAISED_HOVER_BG,
    Rgba8, STRING_TOKENS, SUBPANEL_BG, TEXT_COLUMN, THEME_CSS, UI_FONT, WINDOW_BG,
};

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
fn token_names_are_valid_style_identifiers() {
    for name in token_names() {
        let bytes = name.as_bytes();
        assert!(
            bytes.first().is_some_and(|byte| byte.is_ascii_lowercase()),
            "theme token name must start with an ASCII lowercase letter: `{name}`"
        );
        assert!(
            bytes
                .iter()
                .all(|byte| { byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' }),
            "theme token name contains an invalid style identifier byte: `{name}`"
        );
        assert!(!name.ends_with('-'), "theme token name must not end with `-`: `{name}`");
        assert!(!name.contains("--"), "theme token name must not contain `--`: `{name}`");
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

#[test]
fn stepped_surfaces_and_radii_match_borderless_hierarchy() {
    let ramp = [
        ("window", WINDOW_BG),
        ("field", FIELD_BG),
        ("panel", PANEL_BG),
        ("header", HEADER_BG),
        ("popup", POPUP_BG),
        ("subpanel", SUBPANEL_BG),
        ("hover", HOVER_BG),
        ("control-idle", CONTROL_IDLE_BG),
    ];
    for pair in ramp.windows(2) {
        let (low_name, low) = pair[0];
        let (high_name, high) = pair[1];
        assert!(
            low.red <= high.red,
            "{low_name} ({}) must not be brighter than {high_name} ({})",
            low.red,
            high.red
        );
    }
    assert_eq!(std::hint::black_box(PANEL_RADIUS), 8.0);
    assert_eq!(std::hint::black_box(CONTROL_RADIUS), 4.0);
    assert!(f32::from(std::hint::black_box(DROP_HIGHLIGHT).red) / 255.0 > 0.5);
}

#[test]
fn theme_and_package_stylesheets_use_valid_root_and_tokens() {
    const ALLOWED_WEBKIT: [&str; 4] = [
        "-webkit-text-stroke",
        "-webkit-text-stroke-width",
        "-webkit-text-stroke-color",
        "-webkit-text-fill-color",
    ];
    let base = std::hint::black_box(PACKAGE_BASE_CSS);
    assert!(base.starts_with(THEME_CSS));
    assert!(THEME_CSS.starts_with(":root {"), "theme tokens must sit on :root");
    for tail in base.split("-webkit-").skip(1) {
        let name: String = tail
            .chars()
            .take_while(|character| character.is_ascii_alphanumeric() || *character == '-')
            .collect();
        let full = format!("-webkit-{name}");
        assert!(
            ALLOWED_WEBKIT.contains(&full.as_str()),
            "unsupported vendor-prefixed name `{full}`"
        );
    }
    let accent_hex = format!("#{:02x}{:02x}{:02x}", ACCENT.red, ACCENT.green, ACCENT.blue);
    assert!(THEME_CSS.contains(&accent_hex), "missing {accent_hex} in THEME_CSS");
    for token in [
        "--hairline:",
        "--bg-canvas:",
        "--border-loud:",
        "--t-fast:",
        "--t-med:",
        "--ease:",
    ] {
        assert!(THEME_CSS.contains(token), "missing {token} in THEME_CSS");
    }
}

#[test]
fn theme_stylesheet_carries_widget_classes_and_scrollbar_parts() {
    for selector in [
        ".btn {",
        ".segmented {",
        ".field,\n.field-search {",
        ".select {",
        ".checkbox {",
        "input[type=\"checkbox\"] {",
        "input[type=\"checkbox\"]:checked::after {",
        ".switch {",
        ".num-group {",
        ".subpanel {",
        ".prop-row {",
        ".list-row {",
        ".tree-row {",
        ".project-card {",
        ".choice-card {",
        ".vp-pill {",
        ".dialog-card {",
        ".popover-card {",
        ".inset-box {",
        ".chip {",
        ".status-pill {",
        ".progress {",
        ".banner {",
        ".toast {",
        ".tooltip {",
        "::-acacia-scrollbar {",
        "::-acacia-scrollbar-track {",
        "::-acacia-scrollbar-thumb {",
        "::-acacia-scrollbar-thumb:hover {",
        "::-acacia-scrollbar-button {",
    ] {
        assert!(THEME_CSS.contains(selector), "missing {selector} in THEME_CSS");
    }
}

#[test]
fn every_custom_property_the_stylesheets_read_is_defined() {
    for (name, css) in [("THEME_CSS", THEME_CSS), ("PACKAGE_BASE_CSS", PACKAGE_BASE_CSS)] {
        for read in css.split("var(--").skip(1) {
            let token: String = read
                .chars()
                .take_while(|character| {
                    character.is_ascii_lowercase() || character.is_ascii_digit() || *character == '-'
                })
                .collect();
            let definition = format!("--{token}:");
            assert!(css.contains(&definition), "{name} reads --{token} but never defines it");
        }
    }
}

/// The faces the editor and launcher documents declare beyond the embedded
/// regular face: CSS weight and file stem suffix.
const FONT_FACES: [(u16, &str); 4] = [(500, "Medium"), (600, "SemiBold"), (700, "Bold"), (800, "ExtraBold")];

const REGENERATE: &str = "UPDATE_EDITOR_THEME=1 cargo test -p acacia-editor-theme";

/// Make `path` hold `expected`, or with `UPDATE_EDITOR_THEME` set rewrite it.
fn check_generated(path: &std::path::Path, expected: &[u8]) {
    if std::env::var_os("UPDATE_EDITOR_THEME").is_some() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, expected).unwrap();
        return;
    }
    let actual = std::fs::read(path)
        .unwrap_or_else(|error| panic!("missing {}; regenerate with: {REGENERATE} ({error})", path.display()));
    assert!(
        actual == expected,
        "{} is out of date; regenerate with: {REGENERATE}",
        path.display()
    );
}

#[test]
fn generated_theme_stylesheets_and_fonts_match_source() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let crates_dir = manifest_dir.parent().expect("crates directory");
    let font_faces: String = FONT_FACES
        .iter()
        .map(|(weight, name)| {
            format!(
                "@font-face {{\n    font-family: \"{UI_FONT}\";\n    \
                 src: url(\"fonts/JetBrainsMono-{name}.ttf\");\n    \
                 font-weight: {weight};\n    font-style: normal;\n}}\n\n"
            )
        })
        .collect();
    let stylesheet = format!(
        "/* Generated; do not edit. Regenerate with:\n \
         *     {REGENERATE}\n \
         */\n{font_faces}{THEME_CSS}"
    );
    for app in ["acacia-editor-app", "acacia-launcher-app"] {
        let ui = crates_dir.join(app).join("assets/ui");
        check_generated(&ui.join("theme.css"), stylesheet.as_bytes());
        for (_, name) in FONT_FACES {
            let file = format!("JetBrainsMono-{name}.ttf");
            let source = std::fs::read(manifest_dir.join("fonts").join(&file)).unwrap();
            check_generated(&ui.join("fonts").join(&file), &source);
        }
    }
}

#[test]
fn borderless_luminance_ramp_and_no_legacy_monochrome_hexes() {
    let luma = |color: Rgba8| u16::from(color.red) + u16::from(color.green) + u16::from(color.blue);
    let ramp = [
        ("window", WINDOW_BG),
        ("field", FIELD_BG),
        ("panel", PANEL_BG),
        ("subpanel", SUBPANEL_BG),
        ("control-idle", CONTROL_IDLE_BG),
        ("raised-hover", RAISED_HOVER_BG),
        ("raised-active", RAISED_ACTIVE_BG),
    ];
    for pair in ramp.windows(2) {
        let (low_name, low) = pair[0];
        let (high_name, high) = pair[1];
        assert!(luma(low) < luma(high), "{low_name} must be darker than {high_name}");
    }
    for (name, color) in COLOR_TOKENS {
        assert!(color.alpha > 0, "{name} must not have zero alpha");
    }
    let lowered_theme = THEME_CSS.to_ascii_lowercase();
    let lowered_base = PACKAGE_BASE_CSS.to_ascii_lowercase();
    for legacy in ["#0a0a0a", "#111111", "#343434", "#505050", "#0078d4"] {
        assert!(!lowered_theme.contains(legacy), "THEME_CSS retained {legacy}");
        assert!(!lowered_base.contains(legacy), "PACKAGE_BASE_CSS retained {legacy}");
    }
}
