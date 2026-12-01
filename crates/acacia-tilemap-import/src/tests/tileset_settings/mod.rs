use super::*;

// Helper: parse + merge for a given platform.
fn merge(raw: &str, platform: &str) -> TilesetImportSettings {
    merge_with_defaults(raw, platform).expect("merge_with_defaults failed")
}

// -----------------------------------------------------------------------
// Schema parsing and defaults
// -----------------------------------------------------------------------

#[test]
fn minimal_grid_sidecar_applies_texture_defaults() {
    let raw = r#"
[tileset]
mode = "grid"
cell_size = [16, 16]
"#;
    let settings = merge(raw, "desktop");

    // SlicingMode parsed correctly.
    let mode = settings.tileset.mode.expect("mode should be set");
    assert_eq!(
        mode,
        SlicingMode::Grid {
            cell_size: [16, 16],
            padding: 0,
            offset: [0, 0],
        }
    );

    // Texture defaults applied.
    assert_eq!(settings.texture.filter, Some(acacia_core::FilterMode::Nearest));
    assert_eq!(settings.texture.wrap, Some(acacia_core::TextureWrapMode::Clamp));
    assert_eq!(settings.texture.color_space, Some(acacia_core::TextureColorSpace::Srgb));
    assert_eq!(settings.texture.premultiplied, Some(true));
    assert_eq!(settings.texture.padding, Some(1));
}

// -----------------------------------------------------------------------
// Layered merging
// -----------------------------------------------------------------------

#[test]
fn platform_override_wins_over_top_level() {
    let raw = r#"
[texture]
filter = "linear"

[platform.web]
texture.filter = "nearest"
"#;
    let desktop = merge(raw, "desktop");
    let web = merge(raw, "web");

    assert_eq!(desktop.texture.filter, Some(acacia_core::FilterMode::Linear));
    assert_eq!(web.texture.filter, Some(acacia_core::FilterMode::Nearest));
}

#[test]
fn platform_override_does_not_affect_other_platforms() {
    let raw = r#"
[texture]
filter = "linear"

[platform.mobile]
texture.filter = "nearest"
"#;
    assert_eq!(
        merge(raw, "desktop").texture.filter,
        Some(acacia_core::FilterMode::Linear)
    );
    assert_eq!(
        merge(raw, "mobile").texture.filter,
        Some(acacia_core::FilterMode::Nearest)
    );
}

// -----------------------------------------------------------------------
// TOML round-trip: TiledJson variant
// -----------------------------------------------------------------------

#[test]
fn tiled_json_mode_parses_source_path() {
    let raw = r#"
[tileset]
mode = "tiled_json"
source = "terrain.tsj"
"#;
    let settings = merge(raw, "desktop");
    match settings.tileset.mode {
        Some(SlicingMode::TiledJson { source }) => {
            assert_eq!(source, "terrain.tsj");
        }
        other => panic!("expected TiledJson, got {other:?}"),
    }
}

// -----------------------------------------------------------------------
// Explicit slicing
// -----------------------------------------------------------------------

#[test]
fn explicit_mode_parses_from_toml() {
    let raw = r#"
[tileset]
mode = "explicit"
cell_size = [192, 96]

[[tile]]
id = 16
rect = [1061, 2698, 192, 96]
properties = { offset_x = 96, offset_y = 48 }

[[tile]]
id = 17
rect = [1798, 2682, 192, 96]
"#;
    let settings = merge(raw, "desktop");
    assert!(matches!(
        settings.tileset.mode,
        Some(SlicingMode::Explicit {
            cell_size: Some([192, 96])
        })
    ));
    assert_eq!(settings.tiles.len(), 2);
    assert_eq!(settings.tiles[0].id, 16);
    assert_eq!(settings.tiles[0].rect, Some([1061, 2698, 192, 96]));
    assert_eq!(
        settings.tiles[0].properties.get("offset_x"),
        Some(&acacia_binary::Value::Integer(96))
    );
    assert_eq!(settings.tiles[1].rect, Some([1798, 2682, 192, 96]));
}

#[test]
fn explicit_mode_without_cell_size_parses_to_none_cell_size() {
    // serde's Option-flatten cannot hard-error on the missing field, so
    // the schema carries `cell_size: None` and the importer rejects it
    // (covered by the tileset_importer test).
    let raw = r#"
[tileset]
mode = "explicit"

[[tile]]
id = 0
rect = [0, 0, 16, 16]
"#;
    let settings = merge(raw, "desktop");
    assert!(matches!(
        settings.tileset.mode,
        Some(SlicingMode::Explicit { cell_size: None })
    ));
}

#[test]
fn tileset_table_without_mode_parses_to_none() {
    // [tileset] table present but no `mode` key — should deserialise to
    // mode: None without a parse error. Downstream code is responsible
    // for treating mode-less sidecars as incomplete.
    let raw = r#"
[tileset]
name_prefix = "wall"
"#;
    let settings = merge_with_defaults(raw, "desktop").expect("parse");
    assert!(
        settings.tileset.mode.is_none(),
        "expected mode: None, got {:?}",
        settings.tileset.mode
    );
    assert_eq!(settings.tileset.name_prefix.as_deref(), Some("wall"));
}
