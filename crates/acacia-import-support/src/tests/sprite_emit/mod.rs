use acacia_core::{Rect, Vector2};
use std::collections::BTreeMap;

use super::*;
use glam::Vec2;

#[test]
fn emitter_uses_the_explicit_atlas_fragment() {
    let temp = tempfile::tempdir().expect("create cache directory");
    let texture_id = AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/sprites/hero.png").unwrap();
    let source_path = temp.path().join("sprites/hero.png");
    let analyze_request = acacia_asset::ImportAnalyzeRequest::new(
        texture_id,
        source_key.clone(),
        source_path.to_string_lossy(),
        temp.path().to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(source_key, texture_id)]),
    )
    .unwrap();
    let action = acacia_asset::ImportActionIdentity::new(
        acacia_asset::ImportPrimaryInput::new(
            analyze_request.asset_id(),
            analyze_request.source_key().clone(),
            acacia_asset::hash_bytes(b"test sprite"),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        analyze_request.settings().clone(),
        analyze_request.target().clone(),
        acacia_asset::ImporterActionIdentity::new(
            "sprite-test",
            "test",
            "test",
            "acacia-import-support",
            "acacia-test-engine",
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let ctx = ImportExecuteRequest::new(
        action,
        analyze_request.source_path(),
        temp.path().to_string_lossy(),
        analyze_request.asset_root(),
    )
    .unwrap();
    let emissions = [SpriteEmission {
        id_basis: "idle/0".to_string(),
        name: "idle/0".to_string(),
        rect: Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 16.0)),
        trim_rect: None,
        pivot: Vec2::new(0.5, 0.5),
        border: None,
        mesh: None,
        physics: None,
    }];
    let common = StoredSpriteCommon {
        pixels_per_unit: 100.0,
        color_space: TextureColorSpace::Srgb,
        premultiplied: true,
        filter: FilterMode::Nearest,
        wrap: TextureWrapMode::Clamp,
        normal_map: None,
    };

    let error = emit_sprite_outputs(&ctx, texture_id, "atlas/page_0", 16, 16, &emissions, &common)
        .expect_err("extensionless atlas fragment must be rejected");
    assert!(error.to_string().contains("must end in .acaciadata"));

    let outputs = emit_sprite_outputs(&ctx, texture_id, "atlas/page_0.acaciadata", 16, 16, &emissions, &common)
        .expect("emit sprite assets");

    let atlas_id = ctx.subasset_id("atlas/page_0.acaciadata").unwrap();
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].subasset.as_deref(), Some("sprite/idle/0.acaciadata"));
    assert_eq!(outputs[0].dependencies, vec![atlas_id]);
    assert_eq!(outputs[1].asset_id, atlas_id);
    assert_eq!(outputs[1].subasset.as_deref(), Some("atlas/page_0.acaciadata"));
    assert!(outputs.iter().all(|output| Path::new(&output.output_path).is_file()));
    let atlas_bytes = fs::read(&outputs[1].output_path).expect("read atlas");
    let stored: StoredTextureAtlas =
        acacia_binary::from_value(acacia_binary::binary_value::decode(&atlas_bytes).expect("decode atlas"))
            .expect("deserialize atlas");
    assert_eq!(stored.filter_mode, FilterMode::Nearest);
    assert_eq!(stored.alpha_mode, SpriteAlphaEncoding::Premultiplied);
}

#[test]
fn emit_with_prefix_preserves_normal_map_dep_and_atlas_modes() {
    let temp = tempfile::tempdir().expect("create cache directory");
    let texture_id = AssetId::new();
    let normal_map_id = AssetId::new();
    let source_key = acacia_asset::AssetKey::project("assets/tilesets/terrain.png").unwrap();
    let source_path = temp.path().join("tilesets/terrain.png");
    let analyze_request = acacia_asset::ImportAnalyzeRequest::new(
        texture_id,
        source_key.clone(),
        source_path.to_string_lossy(),
        temp.path().to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(source_key, texture_id)]),
    )
    .unwrap();
    let action = acacia_asset::ImportActionIdentity::new(
        acacia_asset::ImportPrimaryInput::new(
            analyze_request.asset_id(),
            analyze_request.source_key().clone(),
            acacia_asset::hash_bytes(b"test tileset"),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        analyze_request.settings().clone(),
        analyze_request.target().clone(),
        acacia_asset::ImporterActionIdentity::new(
            "sprite-test",
            "test",
            "test",
            "acacia-import-support",
            "acacia-test-engine",
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    let ctx = ImportExecuteRequest::new(
        action,
        analyze_request.source_path(),
        temp.path().to_string_lossy(),
        analyze_request.asset_root(),
    )
    .unwrap();
    let emissions = [SpriteEmission {
        id_basis: "0".to_string(),
        name: "tile/0".to_string(),
        rect: Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 16.0)),
        trim_rect: None,
        pivot: Vec2::new(0.5, 0.5),
        border: None,
        mesh: None,
        physics: None,
    }];
    let common = StoredSpriteCommon {
        pixels_per_unit: 16.0,
        color_space: TextureColorSpace::Linear,
        premultiplied: false,
        filter: FilterMode::Linear,
        wrap: TextureWrapMode::Clamp,
        normal_map: Some(normal_map_id),
    };

    let outputs = emit_sprite_outputs_with_prefix(
        &ctx,
        texture_id,
        "atlas/1.acaciadata",
        "sprite/1",
        16,
        16,
        &emissions,
        &common,
    )
    .expect("emit prefixed sprite assets");

    let atlas_id = ctx.subasset_id("atlas/1.acaciadata").unwrap();
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].subasset.as_deref(), Some("sprite/1/0.acaciadata"));
    assert_eq!(outputs[0].dependencies, vec![atlas_id, normal_map_id]);
    let atlas_bytes = fs::read(&outputs[1].output_path).expect("read atlas");
    let stored: StoredTextureAtlas =
        acacia_binary::from_value(acacia_binary::binary_value::decode(&atlas_bytes).expect("decode atlas"))
            .expect("deserialize atlas");
    assert_eq!(stored.filter_mode, FilterMode::Linear);
    assert_eq!(stored.alpha_mode, SpriteAlphaEncoding::Straight);
}
