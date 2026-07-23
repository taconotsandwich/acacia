use std::fs;
use std::path::Path;

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{
    target_cache_dir, ImportAnalyzeRequest, ImportExecuteRequest, ImportRole, ImportTarget,
    Importer, ImporterSettingValue, ImporterSettings, TextureFormatOverride,
};
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_node::file::{NodeData, COMPONENT_FIELDS_FIELD};
use acacia_render2d::sprite_asset::{
    AlphaMode, ColorSpace, FilterMode, PlaybackDirection, SpriteFilter, SpriteWrap,
    StoredAnimationClip2D, StoredSprite, StoredTextureAtlas,
};
use acacia_tilemap::{StoredTilemapAnimationClip, TileData};
use tempfile::TempDir;

use acacia_aseprite::AsepriteImporter;

#[path = "importer/assertions.rs"]
mod assertions;
#[path = "importer/fixtures.rs"]
mod fixtures;
use assertions::assert_canonical_output_suffixes;
use fixtures::{sparse_tilemap_fixture, tilemap_fixture, two_frame_fixture};

#[test]
fn importer_emits_one_primary_node_and_stable_native_subassets() {
    let fixture = two_frame_fixture();
    let project = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let source = project.path().join("hero.aseprite");
    fs::write(&source, fixture).unwrap();
    let context = context(&source, project.path(), cache.path());
    let result = AsepriteImporter.execute(&context).unwrap();
    assert_canonical_output_suffixes(&result.outputs);

    assert_eq!(result.outputs[0].type_name, "Node");
    assert_eq!(result.outputs[0].asset_id, context.asset_id());
    assert!(result.outputs[0].subasset.is_none());
    assert_eq!(
        result
            .outputs
            .iter()
            .filter(|output| output.subasset.is_none())
            .count(),
        1
    );
    assert!(result
        .outputs
        .iter()
        .all(|output| output.type_name != "BinaryAsset"));
    assert!(result.outputs.iter().all(|output| {
        Path::new(&output.output_path).starts_with(target_cache_dir(cache.path(), context.target()))
    }));

    let fragments = result
        .outputs
        .iter()
        .filter_map(|output| output.subasset.as_deref())
        .collect::<Vec<_>>();
    assert!(!fragments.contains(&"metadata"));
    assert!(fragments.contains(&"sprite/frame/0000.sprite"));
    assert!(fragments.contains(&"sprite/frame/0001.sprite"));
    assert!(fragments.contains(&"animation/default.sprite-anim"));
    assert!(fragments.contains(&"animation/tag/0000.sprite-anim"));
    assert!(fragments.contains(&"animation/slice/0000.sprite-anim"));

    let default = read_animation(
        result
            .outputs
            .iter()
            .find(|output| output.subasset.as_deref() == Some("animation/default.sprite-anim"))
            .unwrap(),
    );
    assert_eq!(default.frames.len(), 2);
    assert_eq!(default.frame_durations, [0.08, 0.12]);
    assert_eq!(default.repeat_count, 0);
    assert_eq!(default.direction, PlaybackDirection::Forward);

    let tagged = read_animation(
        result
            .outputs
            .iter()
            .find(|output| output.subasset.as_deref() == Some("animation/tag/0000.sprite-anim"))
            .unwrap(),
    );
    assert_eq!(tagged.repeat_count, 3);
    assert_eq!(tagged.direction, PlaybackDirection::PingPongReverse);

    let node_bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let node = acacia_node::binary::read_binary(&node_bytes).unwrap();
    assert_eq!(node.nodes.len(), 2);
    assert_eq!(node.nodes[0].name, "hero");
    assert_eq!(node.nodes[1].name, "Layer");
}

#[test]
fn analyzer_accepts_complete_settings() {
    let project = TempDir::new().unwrap();
    let source = project.path().join("hero.ase");
    fs::write(&source, two_frame_fixture()).unwrap();
    let request = analyze_request(
        &source,
        project.path(),
        ImportTarget::default(),
        aseprite_settings(64.0, 2, "linear", "mirror", true, true, "srgb"),
    );
    let analysis = AsepriteImporter.analyze(&request).unwrap();
    assert_eq!(
        analysis.identity_salt(),
        acacia_aseprite::ASEPRITE_IMPORTER_FINGERPRINT
    );
}

#[test]
fn execution_applies_complete_sprite_settings() {
    let fixture = two_frame_fixture();
    let project = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let source = project.path().join("hero.aseprite");
    fs::write(&source, fixture).unwrap();
    let context = context_with_target_and_settings(
        &source,
        project.path(),
        cache.path(),
        ImportTarget::default(),
        aseprite_settings(48.0, 3, "linear", "repeat", false, false, "linear"),
    );

    let result = AsepriteImporter.execute(&context).unwrap();
    let sprite: StoredSprite = read_stored(
        result
            .outputs
            .iter()
            .find(|output| output.type_name == "Sprite")
            .expect("sprite output"),
    );

    assert_eq!(sprite.pixels_per_unit, 48.0);
    assert_eq!(sprite.filter, SpriteFilter::Linear);
    assert_eq!(sprite.wrap, SpriteWrap::Repeat);
    assert_eq!(sprite.color_space, ColorSpace::Linear);
    assert!(!sprite.premultiplied);

    let atlas: StoredTextureAtlas = read_stored(
        result
            .outputs
            .iter()
            .find(|output| output.type_name == "TextureAtlas")
            .expect("atlas output"),
    );
    assert_eq!(atlas.filter_mode, FilterMode::Linear);
    assert_eq!(atlas.alpha_mode, AlphaMode::Straight);

    let texture_bytes = fs::read(
        &result
            .outputs
            .iter()
            .find(|output| output.type_name == "Texture")
            .expect("texture output")
            .output_path,
    )
    .expect("read texture");
    let mip_count = u32::from_le_bytes(texture_bytes[20..24].try_into().expect("mip count bytes"));
    assert_eq!(mip_count, 1);
}

#[test]
fn profile_limit_produces_deterministic_multiple_pages() {
    let project = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let source = project.path().join("hero.aseprite");
    fs::write(&source, two_frame_fixture()).unwrap();
    let target = ImportTarget::new(
        "macos",
        "aarch64",
        ImportRole::Editor,
        TextureFormatOverride::Original,
        6,
    )
    .unwrap();
    let context = context_with_target(&source, project.path(), cache.path(), target);
    let first = AsepriteImporter.execute(&context).unwrap();
    let page_fragments = first
        .outputs
        .iter()
        .filter_map(|output| output.subasset.as_deref())
        .filter(|fragment| fragment.starts_with("texture/page/"))
        .collect::<Vec<_>>();
    assert!(page_fragments.len() > 1);

    let bytes = first
        .outputs
        .iter()
        .map(|output| {
            (
                output.subasset.clone(),
                fs::read(&output.output_path).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let second = AsepriteImporter.execute(&context).unwrap();
    let second_bytes = second
        .outputs
        .iter()
        .map(|output| {
            (
                output.subasset.clone(),
                fs::read(&output.output_path).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(bytes, second_bytes);
}

#[test]
fn importer_emits_native_tilemap_frames_and_animation() {
    let project = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let source = project.path().join("map.aseprite");
    fs::write(&source, tilemap_fixture()).unwrap();
    let context = context_with_target_and_settings(
        &source,
        project.path(),
        cache.path(),
        ImportTarget::default(),
        aseprite_settings(100.0, 1, "nearest", "clamp", false, false, "linear"),
    );
    let result = AsepriteImporter.execute(&context).unwrap();
    assert_canonical_output_suffixes(&result.outputs);
    for texture in result
        .outputs
        .iter()
        .filter(|output| output.type_name == "Texture")
    {
        let bytes = fs::read(&texture.output_path).expect("read tilemap texture");
        let mip_count = u32::from_le_bytes(bytes[20..24].try_into().expect("mip count bytes"));
        assert_eq!(mip_count, 1);
    }

    let tile_data_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("tilemap/0001/frame/0000.bin"))
        .unwrap();
    assert_eq!(
        Path::new(&tile_data_output.output_path)
            .extension()
            .and_then(|extension| extension.to_str()),
        Some("bin")
    );
    let tile_data =
        TileData::from_bytes(&fs::read(&tile_data_output.output_path).unwrap()).unwrap();
    assert_eq!(tile_data.tiles.len(), 1);
    assert_eq!(tile_data.tiles[0].tile_id(), Some(2));
    assert!(tile_data.tiles[0].flip_horizontal());
    assert!(!tile_data.tiles[0].flip_vertical());
    assert!(tile_data.tiles[0].flip_diagonal());

    let animation_output = result
        .outputs
        .iter()
        .find(|output| {
            output.subasset.as_deref() == Some("tilemap/0001/animation/default.tilemap-anim")
        })
        .unwrap();
    let animation: StoredTilemapAnimationClip = read_stored(animation_output);
    assert_eq!(animation.frames.len(), 1);
    assert_eq!(animation.frames[0].tile_data, tile_data_output.asset_id);
    assert_eq!(
        [animation.frames[0].width, animation.frames[0].height],
        [1, 1]
    );
    assert_eq!(animation.frames[0].duration, 0.1);
    assert_eq!(animation.repeat_count, 0);
    assert_eq!(animation.direction, PlaybackDirection::Forward);
    assert!(result.outputs[0]
        .dependencies
        .contains(&animation_output.asset_id));

    let tileset_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("tileset/0001.tileset"))
        .unwrap();
    let unrelated_tileset_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("tileset/0000.tileset"))
        .unwrap();
    let node_bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let node = acacia_node::binary::read_binary(&node_bytes).unwrap();
    let root = node
        .nodes
        .iter()
        .find(|node| node.parent.is_none())
        .unwrap();
    assert_eq!(root.transform_2d.as_ref().unwrap().scale, [2.0, 1.0]);
    assert!(has_component(root, "acacia.render2d.SpriteRenderer2D"));
    assert!(has_component(root, "acacia.render2d.Animator2D"));
    assert!(!has_component(root, "acacia.render2d.Tilemap"));
    assert!(!has_component(root, "acacia.core.Disabled"));

    let tile_layer = node.nodes.iter().find(|node| node.name == "Tiles").unwrap();
    assert_eq!(tile_layer.parent, Some(root.id));
    assert_eq!(tile_layer.components.len(), 3);
    let transform = tile_layer.transform_2d.as_ref().unwrap();
    assert!((transform.position[0] - -0.02).abs() < f32::EPSILON);
    assert!((transform.position[1] - -0.01).abs() < f32::EPSILON);
    assert_eq!(transform.scale, [1.0, 1.0]);

    let tilemap = component_fields(tile_layer, "acacia.render2d.Tilemap");
    assert_eq!(
        asset_field(tilemap, "acacia.render2d.Tilemap", "Tileset"),
        tileset_output.asset_id
    );
    assert_ne!(
        asset_field(tilemap, "acacia.render2d.Tilemap", "Tileset"),
        unrelated_tileset_output.asset_id
    );
    assert_eq!(
        asset_field(tilemap, "acacia.render2d.Tilemap", "TileData"),
        tile_data_output.asset_id
    );
    assert_eq!(
        integer_field(tilemap, "acacia.render2d.Tilemap", "SizeX"),
        1
    );
    assert_eq!(
        integer_field(tilemap, "acacia.render2d.Tilemap", "SizeY"),
        1
    );
    assert_eq!(
        integer_field(tilemap, "acacia.render2d.Tilemap", "SortLayer"),
        0
    );
    assert_eq!(
        integer_field(tilemap, "acacia.render2d.Tilemap", "SortOrder"),
        1
    );
    assert_eq!(
        component_field(tilemap, "acacia.render2d.Tilemap", "Projection").as_str(),
        Some("Orthogonal")
    );

    let animator = component_fields(tile_layer, "acacia.render2d.TilemapAnimator");
    assert_eq!(
        asset_field(animator, "acacia.render2d.TilemapAnimator", "Clip"),
        animation_output.asset_id
    );
    assert_eq!(
        component_field(animator, "acacia.render2d.TilemapAnimator", "Speed").as_float(),
        Some(1.0)
    );
    assert_eq!(
        component_field(animator, "acacia.render2d.TilemapAnimator", "Autoplay").as_bool(),
        Some(false)
    );
    assert!(component_fields(tile_layer, "acacia.core.Disabled").is_empty());
    for asset in [
        tileset_output.asset_id,
        tile_data_output.asset_id,
        animation_output.asset_id,
    ] {
        assert!(result.outputs[0].dependencies.contains(&asset));
    }
}

#[test]
fn native_tilemap_uses_first_authored_cel_position_when_frame_zero_is_empty() {
    let project = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let source = project.path().join("sparse-map.aseprite");
    fs::write(&source, sparse_tilemap_fixture()).unwrap();
    let context = context(&source, project.path(), cache.path());
    let result = AsepriteImporter.execute(&context).unwrap();
    assert_canonical_output_suffixes(&result.outputs);

    let frame_zero = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("tilemap/0001/frame/0000.bin"))
        .unwrap();
    let frame_one = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("tilemap/0001/frame/0001.bin"))
        .unwrap();
    let animation_output = result
        .outputs
        .iter()
        .find(|output| {
            output.subasset.as_deref() == Some("tilemap/0001/animation/default.tilemap-anim")
        })
        .unwrap();
    let animation: StoredTilemapAnimationClip = read_stored(animation_output);
    assert_eq!(animation.frames.len(), 2);
    assert_eq!(animation.frames[0].tile_data, frame_zero.asset_id);
    assert_eq!(
        [animation.frames[0].width, animation.frames[0].height],
        [0, 0]
    );
    assert_eq!(animation.frames[1].tile_data, frame_one.asset_id);
    assert_eq!(
        [animation.frames[1].width, animation.frames[1].height],
        [1, 1]
    );

    let node_bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let node = acacia_node::binary::read_binary(&node_bytes).unwrap();
    let tile_layer = node.nodes.iter().find(|node| node.name == "Tiles").unwrap();
    let transform = tile_layer.transform_2d.as_ref().unwrap();
    assert!((transform.position[0] - -0.02).abs() < f32::EPSILON);
    assert!((transform.position[1] - -0.01).abs() < f32::EPSILON);
    let tilemap = component_fields(tile_layer, "acacia.render2d.Tilemap");
    assert_eq!(
        integer_field(tilemap, "acacia.render2d.Tilemap", "SizeX"),
        0
    );
    assert_eq!(
        integer_field(tilemap, "acacia.render2d.Tilemap", "SizeY"),
        0
    );
    assert_eq!(
        asset_field(tilemap, "acacia.render2d.Tilemap", "TileData"),
        frame_zero.asset_id
    );
    assert!(has_component(tile_layer, "acacia.core.Disabled"));
}

fn has_component(node: &NodeData, descriptor_key: &str) -> bool {
    let key = DescriptorKey::new(descriptor_key).unwrap();
    node.components
        .contains_key(&key.descriptor_id().to_string())
}

fn component_fields<'a>(node: &'a NodeData, descriptor_key: &str) -> &'a Table {
    let key = DescriptorKey::new(descriptor_key).unwrap();
    node.components
        .get(&key.descriptor_id().to_string())
        .and_then(Value::as_table)
        .and_then(|payload| payload.get(COMPONENT_FIELDS_FIELD))
        .and_then(Value::as_table)
        .unwrap()
}

fn component_field<'a>(fields: &'a Table, descriptor_key: &str, field: &str) -> &'a Value {
    let key = DescriptorKey::new(descriptor_key).unwrap();
    fields
        .get(&FieldId::from_component_field(&key, field).to_string())
        .unwrap()
}

fn asset_field(fields: &Table, descriptor_key: &str, field: &str) -> AssetId {
    component_field(fields, descriptor_key, field)
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

fn integer_field(fields: &Table, descriptor_key: &str, field: &str) -> i64 {
    component_field(fields, descriptor_key, field)
        .as_integer()
        .unwrap()
}

fn context(source: &Path, asset_dir: &Path, cache: &Path) -> ImportExecuteRequest {
    context_with_target_and_settings(
        source,
        asset_dir,
        cache,
        ImportTarget::default(),
        AsepriteImporter.settings_schema().defaults(),
    )
}

fn context_with_target(
    source: &Path,
    asset_dir: &Path,
    cache: &Path,
    target: ImportTarget,
) -> ImportExecuteRequest {
    context_with_target_and_settings(
        source,
        asset_dir,
        cache,
        target,
        AsepriteImporter.settings_schema().defaults(),
    )
}

fn context_with_target_and_settings(
    source: &Path,
    asset_dir: &Path,
    cache: &Path,
    target: ImportTarget,
    settings: ImporterSettings,
) -> ImportExecuteRequest {
    let request = analyze_request(source, asset_dir, target.clone(), settings);
    let analysis = AsepriteImporter.analyze(&request).unwrap();
    ImportExecuteRequest::from_analysis(
        &request,
        &analysis,
        cache.join(target.cache_key()).to_string_lossy(),
    )
    .unwrap()
}

fn analyze_request(
    source: &Path,
    asset_dir: &Path,
    target: ImportTarget,
    settings: ImporterSettings,
) -> ImportAnalyzeRequest {
    let asset_id = AssetId::new();
    let file_name = source.file_name().unwrap().to_str().unwrap();
    let source_key = acacia_asset::AssetKey::project(format!("assets/{file_name}")).unwrap();
    ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy(),
        asset_dir.to_string_lossy(),
        settings,
        target,
        [(source_key, asset_id)].into_iter().collect(),
    )
    .unwrap()
}

fn aseprite_settings(
    pixels_per_unit: f64,
    atlas_padding: i64,
    filter: &str,
    wrap: &str,
    generate_mips: bool,
    premultiply: bool,
    color_space: &str,
) -> ImporterSettings {
    ImporterSettings::new([
        (
            "pixels_per_unit",
            ImporterSettingValue::Float(pixels_per_unit),
        ),
        (
            "atlas_padding",
            ImporterSettingValue::Integer(atlas_padding),
        ),
        ("filter", ImporterSettingValue::String(filter.to_string())),
        ("wrap", ImporterSettingValue::String(wrap.to_string())),
        (
            "generate_mips",
            ImporterSettingValue::Boolean(generate_mips),
        ),
        ("premultiply", ImporterSettingValue::Boolean(premultiply)),
        (
            "color_space",
            ImporterSettingValue::String(color_space.to_string()),
        ),
    ])
    .expect("valid Aseprite settings")
}

fn read_animation(output: &acacia_asset::ImportOutput) -> StoredAnimationClip2D {
    read_stored(output)
}

fn read_stored<T: serde::de::DeserializeOwned>(output: &acacia_asset::ImportOutput) -> T {
    let bytes = fs::read(&output.output_path).unwrap();
    let value = acacia_binary::binary_value::decode(&bytes).unwrap();
    acacia_binary::from_value(value).unwrap()
}
