use super::*;
use acacia_core::AssetId;

#[test]
fn css_loader_parses_stylesheet_from_bytes() {
    let loader = CssLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let asset = loader.load(b".x { color: red; }", &mut ctx).expect("should load");
    assert!(
        !asset.stylesheet.rules.is_empty(),
        "parsed stylesheet should contain at least one rule"
    );
}

#[test]
fn css_loader_rejects_invalid_utf8() {
    let loader = CssLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let result = loader.load(&[0xFF, 0xFE], &mut ctx);
    assert!(result.is_err(), "invalid UTF-8 should fail to load");
}

#[test]
fn css_loader_extension() {
    let loader = CssLoader;
    assert_eq!(loader.extensions(), &["css"]);
}

#[test]
fn engine_stylesheet_helpers_round_trip() {
    let parsed = acacia_ui_style::parse_stylesheet(".btn { color: green; }").expect("valid css");
    let asset = crate::engine::cascading_style_sheets(parsed.clone());
    assert_eq!(crate::engine::stylesheet(&asset), &parsed);
}
