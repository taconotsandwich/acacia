//! Integration tests for the glTF 2.0 [`GltfImporter`].
//!
//! These drive `GltfImporter::import` end to end and assert on the emitted asset
//! set. Two kinds of inputs are used:
//!
//! * In-memory GLBs synthesized per test, which keep the geometry/topology
//!   assertions self-contained and reviewable.
//! * CC0 1.0 Universal fixtures from KhronosGroup/glTF-Sample-Assets at
//!   `Models/BoxVertexColors/glTF-Binary/BoxVertexColors.glb` (© 2023, Public)
//!   and `Models/SimpleSkin/glTF-Embedded/SimpleSkin.gltf` (© 2017, Public).
//!   They were downloaded from the corresponding paths below
//!   `raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/`
//!   and exercise the real binary-GLB and embedded-`data:`-URI text-glTF loading
//!   paths plus skeletons and clips. Both source models' Legal declarations
//!   release them into the public domain under CC0 1.0 Universal.
//!
//! Which asset owns the primary id shifts with the `mesh` feature (a mesh when
//! geometry is emitted, otherwise the skeleton or first material), so
//! feature-independent tests locate outputs by role and the decoded-geometry
//! assertions live in a feature-gated module.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput, ImportResult, Importer,
};
use acacia_core::AssetId;
use acacia_gltf::GltfImporter;
use acacia_import_test_support::test_execute_request;
use acacia_node::NodeFile;
use tempfile::TempDir;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// An imported model. `_cache` keeps the on-disk output directory alive for the
/// duration of the assertions, and `_source` keeps any synthesized source dir.
struct Imported {
    result: ImportResult,
    _cache: TempDir,
    _source: Option<TempDir>,
}

fn import_context(source: &Path, cache: &Path) -> ImportExecuteRequest {
    import_context_with_settings(
        source,
        cache,
        acacia_model_import::model_import_settings_schema(acacia_gltf::model_import_capabilities(
            true,
        ))
        .defaults(),
    )
}

fn import_context_with_settings(
    source: &Path,
    cache: &Path,
    settings: acacia_asset::ImporterSettings,
) -> ImportExecuteRequest {
    let request = analyze_request(source, settings);
    let analysis = GltfImporter.analyze(&request).unwrap();
    test_execute_request(&GltfImporter, &request, &analysis, cache)
}

fn analyze_request(
    source: &Path,
    settings: acacia_asset::ImporterSettings,
) -> ImportAnalyzeRequest {
    let source = source.canonicalize().unwrap();
    let asset_root = source.parent().unwrap().to_owned();
    let asset_id = AssetId::new();
    let file_name = source.file_name().unwrap().to_str().unwrap();
    let source_key = acacia_asset::AssetKey::project(format!("assets/{file_name}")).unwrap();
    ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy().into_owned(),
        asset_root.to_string_lossy().into_owned(),
        settings,
        acacia_asset::ImportTarget::default(),
        [(source_key, asset_id)].into_iter().collect(),
    )
    .unwrap()
}

fn import_path(source: &Path) -> Result<Imported, acacia_asset::AssetRegistryError> {
    import_path_with_settings(
        source,
        acacia_model_import::model_import_settings_schema(acacia_gltf::model_import_capabilities(
            true,
        ))
        .defaults(),
    )
}

fn import_path_with_settings(
    source: &Path,
    settings: acacia_asset::ImporterSettings,
) -> Result<Imported, acacia_asset::AssetRegistryError> {
    let cache = tempfile::tempdir().unwrap();
    let request = analyze_request(source, settings);
    let analysis = GltfImporter.analyze(&request)?;
    let ctx = test_execute_request(&GltfImporter, &request, &analysis, cache.path());
    let result = GltfImporter.execute(&ctx, &mut ())?;
    Ok(Imported {
        result,
        _cache: cache,
        _source: None,
    })
}

/// Write `bytes` to a temp file named `name` and import it.
fn import_bytes(name: &str, bytes: &[u8]) -> Imported {
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join(name);
    fs::write(&path, bytes).unwrap();
    let cache = tempfile::tempdir().unwrap();
    let ctx = import_context(&path, cache.path());
    let result = GltfImporter
        .execute(&ctx, &mut ())
        .expect("synthesized import should succeed");
    Imported {
        result,
        _cache: cache,
        _source: Some(source),
    }
}

fn by_subasset<'a>(result: &'a ImportResult, label: &str) -> &'a ImportOutput {
    result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing output {label}"))
}

fn node_file(output: &ImportOutput) -> NodeFile {
    let bytes = fs::read(&output.output_path).unwrap();
    let file = acacia_node::binary::read_binary(&bytes).unwrap();
    // The strict v1 validation node-instance expansion applies to every
    // resolved source; a lenient parse here once masked emitted nodes with no
    // `dimension` key.
    acacia_node::load::resolve_typed_node_dimensions(&file).unwrap();
    file
}

fn find_node<'a>(file: &'a NodeFile, name: &str) -> &'a acacia_node::NodeData {
    file.nodes
        .iter()
        .find(|node| node.name == name.into())
        .unwrap_or_else(|| panic!("missing node {name}"))
}

#[cfg(feature = "animation")]
fn contains_float(value: &acacia_asset::ImporterSettingValue, expected: f64) -> bool {
    match value {
        acacia_asset::ImporterSettingValue::Float(value) => (*value - expected).abs() < 1e-6,
        acacia_asset::ImporterSettingValue::Array(values) => {
            values.iter().any(|value| contains_float(value, expected))
        }
        acacia_asset::ImporterSettingValue::Table(table) => {
            table.values().any(|value| contains_float(value, expected))
        }
        _ => false,
    }
}

// -- GLB synthesis -----------------------------------------------------------

/// Wrap a JSON string and binary buffer into a valid GLB container.
fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let json_bytes = json.as_bytes();
    let json_pad = (json_bytes.len() + 3) & !3;
    let mut json_chunk = json_bytes.to_vec();
    json_chunk.resize(json_pad, 0x20);

    let bin_pad = (bin.len() + 3) & !3;
    let mut bin_chunk = bin.to_vec();
    bin_chunk.resize(bin_pad, 0x00);

    let has_bin = !bin.is_empty();
    let total = 12 + 8 + json_pad + if has_bin { 8 + bin_pad } else { 0 };

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_pad as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    out.extend_from_slice(&json_chunk);
    if has_bin {
        out.extend_from_slice(&(bin_pad as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
        out.extend_from_slice(&bin_chunk);
    }
    out
}

fn push_indices(bin: &mut Vec<u8>, indices: &[u16]) {
    for index in indices {
        bin.extend_from_slice(&index.to_le_bytes());
    }
}

fn push_positions(bin: &mut Vec<u8>, positions: &[[f32; 3]]) {
    for position in positions {
        for component in position {
            bin.extend_from_slice(&component.to_le_bytes());
        }
    }
}

fn pad_to_four(bin: &mut Vec<u8>) {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
}

/// One triangle: a single mesh with a single indexed primitive.
fn triangle_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    push_indices(&mut bin, &[0, 1, 2]);
    pad_to_four(&mut bin);
    let pos_off = bin.len();
    push_positions(
        &mut bin,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    );

    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1}},"indices":0}}]}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{pos_off},"byteLength":36}}],
"buffers":[{{"byteLength":{}}}]}}"#,
        bin.len()
    );
    glb(&json, &bin)
}

/// One mesh with two primitives -> a parent transform node plus one child mesh
/// node per primitive.
fn two_primitive_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    push_indices(&mut bin, &[0, 1, 2]);
    pad_to_four(&mut bin);
    let idx_b_off = bin.len();
    push_indices(&mut bin, &[0, 1, 2]);
    pad_to_four(&mut bin);
    let pos_a_off = bin.len();
    push_positions(
        &mut bin,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    );
    let pos_b_off = bin.len();
    push_positions(
        &mut bin,
        &[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0]],
    );

    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"name":"Quads","mesh":0}}],
"meshes":[{{"primitives":[
 {{"attributes":{{"POSITION":2}},"indices":0}},
 {{"attributes":{{"POSITION":3}},"indices":1}}]}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":2,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}},
 {{"bufferView":3,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[0.0,1.0,1.0]}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{idx_b_off},"byteLength":6}},
 {{"buffer":0,"byteOffset":{pos_a_off},"byteLength":36}},
 {{"buffer":0,"byteOffset":{pos_b_off},"byteLength":36}}],
"buffers":[{{"byteLength":{}}}]}}"#,
        bin.len()
    );
    glb(&json, &bin)
}

#[cfg(feature = "animation")]
fn unskinned_translation_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    for value in [0.0f32, 1.0] {
        bin.extend_from_slice(&value.to_le_bytes());
    }
    let translation_offset = bin.len();
    push_positions(&mut bin, &[[1.0, 2.0, 3.0], [5.0, 2.0, 3.0]]);
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"name":"AnimatedNode","translation":[1.0,2.0,3.0],"scale":[2.0,3.0,4.0]}}],
"animations":[{{"name":"Move","samplers":[{{"input":0,"output":1,"interpolation":"LINEAR"}}],
"channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}}]}}],
"accessors":[
 {{"bufferView":0,"componentType":5126,"type":"SCALAR","count":2,"min":[0.0],"max":[1.0]}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":2}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":8}},
 {{"buffer":0,"byteOffset":{translation_offset},"byteLength":24}}],
"buffers":[{{"byteLength":{}}}]}}"#,
        bin.len()
    );
    glb(&json, &bin)
}

#[cfg(all(feature = "mesh", feature = "animation"))]
fn unskinned_morph_animation_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    push_indices(&mut bin, &[0, 1, 2]);
    pad_to_four(&mut bin);
    let position_offset = bin.len();
    push_positions(
        &mut bin,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    );
    let morph_offset = bin.len();
    push_positions(
        &mut bin,
        &[[0.0, 0.0, 0.0], [0.2, 0.0, 0.0], [0.0, 0.2, 0.0]],
    );
    let time_offset = bin.len();
    for value in [0.0f32, 1.0] {
        bin.extend_from_slice(&value.to_le_bytes());
    }
    let weight_offset = bin.len();
    for value in [0.0f32, 1.0] {
        bin.extend_from_slice(&value.to_le_bytes());
    }
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"name":"MorphMesh","mesh":0}}],
"meshes":[{{"weights":[0.0],"extras":{{"targetNames":["Smile"]}},"primitives":[{{
"attributes":{{"POSITION":1}},"indices":0,"targets":[{{"POSITION":2}}]}}]}}],
"animations":[{{"name":"Smile","samplers":[{{"input":3,"output":4,"interpolation":"LINEAR"}}],
"channels":[{{"sampler":0,"target":{{"node":0,"path":"weights"}}}}]}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}},
 {{"bufferView":2,"componentType":5126,"type":"VEC3","count":3}},
 {{"bufferView":3,"componentType":5126,"type":"SCALAR","count":2,"min":[0.0],"max":[1.0]}},
 {{"bufferView":4,"componentType":5126,"type":"SCALAR","count":2}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{position_offset},"byteLength":36}},
 {{"buffer":0,"byteOffset":{morph_offset},"byteLength":36}},
 {{"buffer":0,"byteOffset":{time_offset},"byteLength":8}},
 {{"buffer":0,"byteOffset":{weight_offset},"byteLength":8}}],
"buffers":[{{"byteLength":{}}}]}}"#,
        bin.len()
    );
    glb(&json, &bin)
}

#[cfg(feature = "animation")]
fn animated_non_joint_ancestor_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    for value in [0.0f32, 1.0] {
        bin.extend_from_slice(&value.to_le_bytes());
    }
    let translation_offset = bin.len();
    push_positions(&mut bin, &[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"name":"Armature","children":[1]}},{{"name":"Pivot","children":[2],"translation":[0.0,0.5,0.0]}},{{"name":"Joint","translation":[0.0,1.0,0.0]}}],
"skins":[{{"joints":[2]}}],
"animations":[{{"samplers":[{{"input":0,"output":1}}],
"channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}}]}}],
"accessors":[
 {{"bufferView":0,"componentType":5126,"type":"SCALAR","count":2,"min":[0.0],"max":[1.0]}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":2}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":8}},
 {{"buffer":0,"byteOffset":{translation_offset},"byteLength":24}}],
"buffers":[{{"byteLength":{}}}]}}"#,
        bin.len()
    );
    glb(&json, &bin)
}

#[cfg(feature = "animation")]
fn out_of_scene_child_first_skin_glb() -> Vec<u8> {
    glb(
        r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[2]}],
"nodes":[{"name":"Parent","children":[1]},{"name":"Child"},{"name":"SceneRoot"}],
"skins":[{"joints":[1,0]}]}"#,
        &[],
    )
}

#[cfg(all(feature = "mesh", feature = "animation"))]
fn same_named_morphs_on_two_nodes_glb() -> Vec<u8> {
    let mut bin = Vec::new();
    push_indices(&mut bin, &[0, 1, 2]);
    pad_to_four(&mut bin);
    let position_offset = bin.len();
    push_positions(
        &mut bin,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    );
    let morph_offset = bin.len();
    push_positions(
        &mut bin,
        &[[0.0, 0.0, 0.0], [0.2, 0.0, 0.0], [0.0, 0.2, 0.0]],
    );
    let time_offset = bin.len();
    for value in [0.0f32, 1.0] {
        bin.extend_from_slice(&value.to_le_bytes());
    }
    let weight_a_offset = bin.len();
    for value in [0.0f32, 0.25] {
        bin.extend_from_slice(&value.to_le_bytes());
    }
    let weight_b_offset = bin.len();
    for value in [0.0f32, 0.75] {
        bin.extend_from_slice(&value.to_le_bytes());
    }
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0,1]}}],
"nodes":[{{"name":"FaceA","mesh":0}},{{"name":"FaceB","mesh":1}}],
"meshes":[
 {{"extras":{{"targetNames":["Smile"]}},"primitives":[{{"attributes":{{"POSITION":1}},"indices":0,"targets":[{{"POSITION":2}}]}}]}},
 {{"extras":{{"targetNames":["Smile"]}},"primitives":[{{"attributes":{{"POSITION":1}},"indices":0,"targets":[{{"POSITION":2}}]}}]}}],
"animations":[{{"samplers":[{{"input":3,"output":4}},{{"input":3,"output":5}}],"channels":[
 {{"sampler":0,"target":{{"node":0,"path":"weights"}}}},
 {{"sampler":1,"target":{{"node":1,"path":"weights"}}}}]}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}},
 {{"bufferView":2,"componentType":5126,"type":"VEC3","count":3}},
 {{"bufferView":3,"componentType":5126,"type":"SCALAR","count":2,"min":[0.0],"max":[1.0]}},
 {{"bufferView":4,"componentType":5126,"type":"SCALAR","count":2}},
 {{"bufferView":5,"componentType":5126,"type":"SCALAR","count":2}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{position_offset},"byteLength":36}},
 {{"buffer":0,"byteOffset":{morph_offset},"byteLength":36}},
 {{"buffer":0,"byteOffset":{time_offset},"byteLength":8}},
 {{"buffer":0,"byteOffset":{weight_a_offset},"byteLength":8}},
 {{"buffer":0,"byteOffset":{weight_b_offset},"byteLength":8}}],
"buffers":[{{"byteLength":{}}}]}}"#,
        bin.len()
    );
    glb(&json, &bin)
}

#[path = "import/cases.rs"]
mod cases;
