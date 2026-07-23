use std::fs;
use std::io::Write;
use std::path::Path;

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{ImportContext, ImportRole, ImportTarget, Importer, TextureFormatOverride};
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_node::file::{NodeData, COMPONENT_FIELDS_FIELD};
use acacia_render2d::sprite_asset::{PlaybackDirection, StoredAnimationClip2D};
use acacia_tilemap::{StoredTilemapAnimationClip, TileData};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use tempfile::TempDir;

use acacia_aseprite::AsepriteImporter;

#[path = "importer/assertions.rs"]
mod assertions;
use assertions::assert_canonical_output_suffixes;

#[test]
fn importer_emits_one_primary_node_and_stable_native_subassets() {
    let fixture = two_frame_fixture();
    let project = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let source = project.path().join("hero.aseprite");
    fs::write(&source, fixture).unwrap();
    let mut context = context(&source, project.path(), cache.path());
    let result = AsepriteImporter.import(&mut context).unwrap();
    assert_canonical_output_suffixes(&result.outputs);

    assert_eq!(result.outputs[0].type_name, "Node");
    assert_eq!(result.outputs[0].asset_id, context.asset_id);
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
        Path::new(&output.output_path).starts_with(cache.path().join(context.target.cache_key()))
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
fn analyzer_claims_only_the_exact_sidecar() {
    let project = TempDir::new().unwrap();
    let source = project.path().join("hero.ase");
    fs::write(&source, two_frame_fixture()).unwrap();
    let analysis = AsepriteImporter
        .analyze(
            &source,
            project.path(),
            &acacia_asset::ImporterSettings::empty(),
        )
        .unwrap();
    let sidecar = project.path().join("hero.ase.asepriteimport");
    assert_eq!(
        analysis.claimed_sources.as_slice(),
        std::slice::from_ref(&sidecar)
    );
    assert_eq!(analysis.fingerprint_inputs, [sidecar]);
}

#[test]
fn profile_limit_produces_deterministic_multiple_pages() {
    let project = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let source = project.path().join("hero.aseprite");
    fs::write(&source, two_frame_fixture()).unwrap();
    let mut context = context(&source, project.path(), cache.path());
    context.target = ImportTarget::new(
        "macos",
        "aarch64",
        ImportRole::Editor,
        TextureFormatOverride::Original,
        6,
    )
    .unwrap();
    let first = AsepriteImporter.import(&mut context).unwrap();
    let page_fragments = first
        .outputs
        .iter()
        .filter_map(|output| output.subasset.as_deref())
        .filter(|fragment| fragment.starts_with("texture/page/"))
        .collect::<Vec<_>>();
    assert!(page_fragments.len() > 1);

    let hashes = first
        .outputs
        .iter()
        .map(|output| (output.subasset.clone(), output.output_hash.clone()))
        .collect::<Vec<_>>();
    let second = AsepriteImporter.import(&mut context).unwrap();
    let second_hashes = second
        .outputs
        .iter()
        .map(|output| (output.subasset.clone(), output.output_hash.clone()))
        .collect::<Vec<_>>();
    assert_eq!(hashes, second_hashes);
}

#[test]
fn importer_emits_native_tilemap_frames_and_animation() {
    let project = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let source = project.path().join("map.aseprite");
    fs::write(&source, tilemap_fixture()).unwrap();
    let mut context = context(&source, project.path(), cache.path());
    let result = AsepriteImporter.import(&mut context).unwrap();
    assert_canonical_output_suffixes(&result.outputs);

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
    let mut context = context(&source, project.path(), cache.path());
    let result = AsepriteImporter.import(&mut context).unwrap();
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

fn context(source: &Path, asset_dir: &Path, cache: &Path) -> ImportContext {
    let mut context = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy(),
        cache.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    );
    context.asset_dir = Some(asset_dir.to_string_lossy().to_string());
    context.source_relative_path = Some("hero.aseprite".to_string());
    context.target = ImportTarget::default();
    context
}

fn read_animation(output: &acacia_asset::ImportOutput) -> StoredAnimationClip2D {
    read_stored(output)
}

fn read_stored<T: serde::de::DeserializeOwned>(output: &acacia_asset::ImportOutput) -> T {
    let bytes = fs::read(&output.output_path).unwrap();
    let value = acacia_binary::binary_value::decode(&bytes).unwrap();
    acacia_binary::from_value(value).unwrap()
}

fn two_frame_fixture() -> Vec<u8> {
    let mut bytes = header(2, 2, 2);
    let frame0 = vec![
        chunk(0x2004, layer_payload()),
        chunk(0x2005, cel_payload([255, 0, 0, 255], 2, 2)),
        chunk(0x2018, tags_payload()),
        chunk(0x2022, slice_payload()),
    ];
    push_frame(&mut bytes, 80, &frame0);
    let frame1 = vec![chunk(0x2005, cel_payload([0, 255, 0, 255], 2, 2))];
    push_frame(&mut bytes, 120, &frame1);
    let size = bytes.len() as u32;
    bytes[0..4].copy_from_slice(&size.to_le_bytes());
    bytes
}

fn tilemap_fixture() -> Vec<u8> {
    let mut bytes = header_with_pixel_ratio(1, 8, 6, [2, 1]);
    let chunks = vec![
        chunk(0x2023, tileset_payload(3, "Unused", 10)),
        chunk(0x2023, tileset_payload(7, "Sparse", 20)),
        chunk(0x2004, image_layer_payload("Backdrop")),
        chunk(0x2004, tilemap_layer_payload()),
        chunk(0x2005, tilemap_cel_payload(1, 2, 3)),
    ];
    push_frame(&mut bytes, 100, &chunks);
    let size = bytes.len() as u32;
    bytes[0..4].copy_from_slice(&size.to_le_bytes());
    bytes
}

fn sparse_tilemap_fixture() -> Vec<u8> {
    let mut bytes = header_with_pixel_ratio(2, 8, 6, [2, 1]);
    let frame_zero = vec![
        chunk(0x2023, tileset_payload(3, "Unused", 10)),
        chunk(0x2023, tileset_payload(7, "Sparse", 20)),
        chunk(0x2004, image_layer_payload("Backdrop")),
        chunk(0x2004, tilemap_layer_payload()),
    ];
    push_frame(&mut bytes, 100, &frame_zero);
    let frame_one = vec![chunk(0x2005, tilemap_cel_payload(1, 2, 3))];
    push_frame(&mut bytes, 120, &frame_one);
    let size = bytes.len() as u32;
    bytes[0..4].copy_from_slice(&size.to_le_bytes());
    bytes
}

fn header(frames: u16, width: u16, height: u16) -> Vec<u8> {
    header_with_pixel_ratio(frames, width, height, [1, 1])
}

fn header_with_pixel_ratio(frames: u16, width: u16, height: u16, pixel_ratio: [u8; 2]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0xa5e0u16.to_le_bytes());
    bytes.extend_from_slice(&frames.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&100u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes.push(0);
    bytes.extend_from_slice(&[0; 3]);
    bytes.extend_from_slice(&256u16.to_le_bytes());
    bytes.extend_from_slice(&pixel_ratio);
    bytes.extend_from_slice(&[0; 8]);
    bytes.extend_from_slice(&[0; 84]);
    assert_eq!(bytes.len(), 128);
    bytes
}

fn push_frame(bytes: &mut Vec<u8>, duration: u16, chunks: &[Vec<u8>]) {
    let start = bytes.len();
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0xf1fau16.to_le_bytes());
    bytes.extend_from_slice(&(chunks.len() as u16).to_le_bytes());
    bytes.extend_from_slice(&duration.to_le_bytes());
    bytes.extend_from_slice(&[0; 2]);
    bytes.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for chunk in chunks {
        bytes.extend_from_slice(chunk);
    }
    let size = (bytes.len() - start) as u32;
    bytes[start..start + 4].copy_from_slice(&size.to_le_bytes());
}

fn chunk(kind: u16, payload: Vec<u8>) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&((payload.len() + 6) as u32).to_le_bytes());
    bytes.extend_from_slice(&kind.to_le_bytes());
    bytes.extend_from_slice(&payload);
    bytes
}

fn layer_payload() -> Vec<u8> {
    image_layer_payload("Layer")
}

fn image_layer_payload(name: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes.push(255);
    bytes.extend_from_slice(&[0; 3]);
    push_string(&mut bytes, name);
    bytes
}

fn cel_payload(color: [u8; 4], width: u16, height: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&0i16.to_le_bytes());
    bytes.extend_from_slice(&0i16.to_le_bytes());
    bytes.push(255);
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&0i16.to_le_bytes());
    bytes.extend_from_slice(&[0; 5]);
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    let mut pixels = Vec::new();
    for _ in 0..u32::from(width) * u32::from(height) {
        pixels.extend_from_slice(&color);
    }
    bytes.extend_from_slice(&zlib(&pixels));
    bytes
}

fn tileset_payload(id: u32, name: &str, base: u8) -> Vec<u8> {
    let pixels = [
        0,
        0,
        0,
        0,
        base,
        base.saturating_add(20),
        base.saturating_add(40),
        255,
        base.saturating_add(60),
        base.saturating_add(80),
        base.saturating_add(100),
        255,
    ];
    let compressed = zlib(&pixels);
    let mut payload = Vec::new();
    payload.extend_from_slice(&id.to_le_bytes());
    payload.extend_from_slice(&6u32.to_le_bytes());
    payload.extend_from_slice(&3u32.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1i16.to_le_bytes());
    payload.extend_from_slice(&[0; 14]);
    push_string(&mut payload, name);
    payload.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    payload.extend_from_slice(&compressed);
    payload
}

fn tilemap_layer_payload() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&2u16.to_le_bytes());
    payload.extend_from_slice(&[0; 8]);
    payload.push(255);
    payload.extend_from_slice(&[0; 3]);
    push_string(&mut payload, "Tiles");
    payload.extend_from_slice(&7u32.to_le_bytes());
    payload
}

fn tilemap_cel_payload(layer: u16, x: i16, y: i16) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&layer.to_le_bytes());
    payload.extend_from_slice(&x.to_le_bytes());
    payload.extend_from_slice(&y.to_le_bytes());
    payload.push(255);
    payload.extend_from_slice(&3u16.to_le_bytes());
    payload.extend_from_slice(&0i16.to_le_bytes());
    payload.extend_from_slice(&[0; 5]);
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&1u16.to_le_bytes());
    payload.extend_from_slice(&32u16.to_le_bytes());
    payload.extend_from_slice(&0x0000_ff00u32.to_le_bytes());
    payload.extend_from_slice(&1u32.to_le_bytes());
    payload.extend_from_slice(&2u32.to_le_bytes());
    payload.extend_from_slice(&4u32.to_le_bytes());
    payload.extend_from_slice(&[0; 10]);
    let raw = (2u32 << 8) | 1 | 4;
    payload.extend_from_slice(&zlib(&raw.to_le_bytes()));
    payload
}

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn tags_payload() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.push(3);
    bytes.extend_from_slice(&3u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 6]);
    bytes.extend_from_slice(&[0; 4]);
    push_string(&mut bytes, "bounce");
    bytes
}

fn slice_payload() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    push_string(&mut bytes, "body");
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&0i32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes
}

fn push_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u16).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}
