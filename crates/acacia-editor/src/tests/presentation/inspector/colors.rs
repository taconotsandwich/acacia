use super::*;
#[cfg(feature = "editor-package-acacia-ui")]
use crate::presentation::ui_document::css_swatch_color;
use crate::theme::Rgba8;

#[test]
fn parse_swatch_color_handles_rgba_rgb_and_invalid() {
    assert_eq!(
        parse_swatch_color("0.2, 0.4, 0.6, 1"),
        Rgba8::new(51, 102, 153, 255)
    );
    assert_eq!(
        parse_swatch_color("0.2, 0.4, 0.6"),
        Rgba8::new(51, 102, 153, 255)
    );
    let transparent = Rgba8::new(0, 0, 0, 0);
    assert_eq!(parse_swatch_color(""), transparent);
    assert_eq!(parse_swatch_color("0.2, oops, 0.6"), transparent);
    assert_eq!(parse_swatch_color("0.1, 0.2"), transparent);
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn css_swatch_color_handles_hex_and_named_values() {
    assert_eq!(
        css_swatch_color("#3c2a1f"),
        Rgba8::new(0x3c, 0x2a, 0x1f, 255)
    );
    assert_eq!(css_swatch_color("#fff"), Rgba8::new(255, 255, 255, 255));
    assert_eq!(css_swatch_color("white"), Rgba8::new(255, 255, 255, 255));
    assert_eq!(css_swatch_color("transparent"), Rgba8::new(0, 0, 0, 0));
}

#[test]
fn color_row_derives_swatch_and_keeps_raw_value() {
    let field = ref_field("color", "0.2, 0.4, 0.6, 1");
    let row = inspector_row(&field, &options(&[], &[]));

    assert_eq!(row.value.as_str(), "0.2, 0.4, 0.6, 1");
    assert_eq!(row.swatch_color, Rgba8::new(51, 102, 153, 255));
    // Non-reference rows never carry a raw reference value.
    assert_eq!(row.raw_value.as_str(), "");
}

#[test]
fn implied_alpha_color_matches_rgb_channel_formatting() {
    // A 3-component color leaves alpha implied opaque. All four channels must
    // read with one precision: the synthesized alpha adopts the sibling
    // channels' decimals rather than a bare canonical "1".
    let field = ref_field("color", "1.000, 1.000, 1.000");
    let row = inspector_row(&field, &options(&[], &[]));

    assert_eq!(row.editor_kind.as_str(), "rgba");
    assert_eq!(row.value_x.as_str(), "1.000");
    assert_eq!(row.value_y.as_str(), "1.000");
    assert_eq!(row.value_z.as_str(), "1.000");
    assert_eq!(row.value_w.as_str(), "1.000");
}

#[test]
fn asset_row_resolves_label_and_carries_raw_value() {
    let assets = vec![
        AssetEntry::new("asset-1", "Hero", "acacia.image.texture", "art/hero.png"),
        AssetEntry::new("asset-2", "Brick", "acacia.image.texture", "art/brick.png"),
    ];
    let field = ref_field("asset", "asset-2");
    let row = inspector_row(&field, &options(&assets, &[]));

    // The inline slot shows the human label; `raw_value` carries the UUID the
    // searchable picker highlights.
    assert_eq!(row.value.as_str(), "Brick");
    assert_eq!(row.raw_value.as_str(), "asset-2");
}

#[test]
fn asset_row_shows_none_for_unset_reference() {
    let assets = vec![AssetEntry::new(
        "asset-1",
        "Hero",
        "acacia.image.texture",
        "art/hero.png",
    )];
    let field = ref_field("asset", "");
    let row = inspector_row(&field, &options(&assets, &[]));

    // An empty id is the unset state, not a dangling reference: it reads
    // "None" like the picker's clear entry instead of "missing:".
    assert_eq!(row.value.as_str(), "None");
    assert_eq!(row.raw_value.as_str(), "");
}

#[test]
fn asset_row_marks_dangling_reference() {
    let assets = vec![AssetEntry::new(
        "asset-1",
        "Hero",
        "acacia.image.texture",
        "art/hero.png",
    )];
    let field = ref_field("asset", "ghost-id");
    let row = inspector_row(&field, &options(&assets, &[]));

    assert!(
        row.value.as_str().starts_with("missing:"),
        "dangling asset id should surface as a missing marker, got {:?}",
        row.value.as_str()
    );
    // The raw (unresolved) id is still carried so the picker reflects the
    // dangling selection rather than silently showing "None".
    assert_eq!(row.raw_value.as_str(), "ghost-id");
}
