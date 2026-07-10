//! Integration tests for the glTF 2.0 [`GltfImporter`].
//!
//! These drive `GltfImporter::import` end to end and assert on the emitted asset
//! set. Two kinds of inputs are used:
//!
//! * In-memory GLBs synthesized per test, which keep the geometry/topology
//!   assertions self-contained and reviewable.
//! * Small CC0 fixtures from the Khronos glTF-Sample-Assets repository (see
//!   `tests/fixtures/README.md`), which exercise the real binary-GLB and
//!   embedded-`data:`-URI text-glTF loading paths plus skeletons and clips.
//!
//! Which asset owns the primary id shifts with the `mesh` feature (a mesh when
//! geometry is emitted, otherwise the skeleton or first material), so
//! feature-independent tests locate outputs by role and the decoded-geometry
//! assertions live in a feature-gated module.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{ImportContext, ImportOutput, ImportResult, Importer};
use acacia_core::AssetId;
use acacia_gltf::GltfImporter;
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

fn import_path(source: &Path) -> Result<Imported, acacia_asset::AssetRegistryError> {
    let cache = tempfile::tempdir().unwrap();
    let mut ctx = ImportContext::new(
        AssetId::new(),
        source.to_string_lossy().into_owned(),
        cache.path().to_string_lossy().into_owned(),
    );
    let result = GltfImporter.import(&mut ctx)?;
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
    let mut ctx = ImportContext::new(
        AssetId::new(),
        path.to_string_lossy().into_owned(),
        cache.path().to_string_lossy().into_owned(),
    );
    let result = GltfImporter
        .import(&mut ctx)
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
    let text = fs::read_to_string(&output.output_path).unwrap();
    let file = acacia_node::parse_node_file(&text).unwrap();
    // The strict v1 validation node-instance expansion applies to every
    // resolved source; a lenient parse here once masked emitted nodes with no
    // `dimension` key.
    acacia_node::load::resolve_typed_node_dimensions(&file).unwrap();
    file
}

fn find_node<'a>(file: &'a NodeFile, name: &str) -> &'a acacia_node::NodeData {
    file.nodes
        .iter()
        .find(|node| node.name == name)
        .unwrap_or_else(|| panic!("missing node {name}"))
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
    while bin.len() % 4 != 0 {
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

// -- feature-independent behavior --------------------------------------------

#[test]
fn triangle_glb_imports_successfully() {
    let imported = import_bytes("triangle.glb", &triangle_glb());
    assert!(!imported.result.outputs.is_empty());
    // A node file is always emitted, independent of the mesh feature.
    let file = node_file(by_subasset(&imported.result, "node.acacia"));
    assert!(!file.nodes.is_empty());
}

#[test]
fn multi_primitive_mesh_splits_into_child_nodes() {
    let imported = import_bytes("quads.glb", &two_primitive_glb());
    let file = node_file(by_subasset(&imported.result, "node.acacia"));

    // The multi-primitive node becomes a plain parent with one child per
    // primitive; this holds regardless of whether geometry is emitted.
    let parent = find_node(&file, "Quads");
    let child0 = find_node(&file, "Quads Primitive 0");
    let child1 = find_node(&file, "Quads Primitive 1");
    assert_eq!(child0.parent, Some(parent.id));
    assert_eq!(child1.parent, Some(parent.id));
}

#[test]
fn invalid_glb_is_rejected() {
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("bad.glb");
    fs::write(&path, b"this is not a glb file").unwrap();
    assert!(import_path(&path).is_err());
}

#[test]
fn cc0_fixtures_all_import() {
    let dir = fixtures_dir();
    for name in ["BoxVertexColors.glb", "SimpleSkinEmbedded.gltf"] {
        let path = dir.join(name);
        let imported = import_path(&path)
            .unwrap_or_else(|err| panic!("fixture {name} failed to import: {err:?}"));
        assert!(
            !imported.result.outputs.is_empty(),
            "fixture {name} produced no outputs"
        );
    }
}

// -- dirty-tracking: external buffers and images feed the input fingerprint --

/// Write a text `.gltf` whose geometry lives in an external `.bin` and whose
/// base-color texture is an external image, next to those sibling files.
/// Returns the temp dir plus the resolved buffer/image paths.
fn stage_external_gltf() -> (TempDir, PathBuf, PathBuf, PathBuf) {
    // A single textured triangle: indices, positions, and UVs in one buffer.
    let mut bin: Vec<u8> = Vec::new();
    push_indices(&mut bin, &[0, 1, 2]);
    pad_to_four(&mut bin);
    let pos_off = bin.len();
    push_positions(
        &mut bin,
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    );
    let uv_off = bin.len();
    for uv in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
        for component in uv {
            bin.extend_from_slice(&component.to_le_bytes());
        }
    }
    let bin_len = bin.len();

    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1,"TEXCOORD_0":2}},"indices":0,"material":0}}]}}],
"materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],
"textures":[{{"source":0}}],
"images":[{{"uri":"textures/wood.png"}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}},
 {{"bufferView":2,"componentType":5126,"type":"VEC2","count":3}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{pos_off},"byteLength":36}},
 {{"buffer":0,"byteOffset":{uv_off},"byteLength":24}}],
"buffers":[{{"uri":"geometry.bin","byteLength":{bin_len}}}]}}"#
    );

    let dir = tempfile::tempdir().unwrap();
    let gltf = dir.path().join("scene.gltf");
    fs::write(&gltf, json).unwrap();
    let buffer = dir.path().join("geometry.bin");
    fs::write(&buffer, &bin).unwrap();
    let textures = dir.path().join("textures");
    fs::create_dir_all(&textures).unwrap();
    let image = textures.join("wood.png");
    // Passthrough emission writes bytes verbatim (no decode), so a stub PNG is
    // enough to exercise the external-image resolution and input-tracking path.
    fs::write(&image, b"\x89PNG\r\n\x1a\nstub-image-bytes").unwrap();
    (dir, gltf, buffer, image)
}

/// The external `.bin` buffer and external image a `.gltf` references are both
/// registered as import inputs, and that set is exactly what `input_files_for`
/// reports up front (via `gltf_model_input_files`), so the pre-flight and
/// post-import fingerprints agree and the importer does not re-run every pass.
#[test]
fn external_buffer_and_image_are_tracked_and_match_input_files_for() {
    let (_dir, gltf, buffer, image) = stage_external_gltf();

    let cache = tempfile::tempdir().unwrap();
    let mut ctx = ImportContext::new(
        AssetId::new(),
        gltf.to_string_lossy().into_owned(),
        cache.path().to_string_lossy().into_owned(),
    );
    GltfImporter
        .import(&mut ctx)
        .expect("external-file glTF import should succeed");

    let mut registered = ctx.input_files.clone();
    registered.sort();
    assert!(
        registered.contains(&buffer),
        "external buffer must be a registered input: {registered:?}"
    );
    assert!(
        registered.contains(&image),
        "external image must be a registered input: {registered:?}"
    );

    let mut declared = acacia_gltf::gltf_model_input_files(&gltf);
    declared.sort();
    assert_eq!(
        declared, registered,
        "input_files_for must equal the set import registers"
    );
}

/// Set `ACACIA_TEST_GLTF` to a real `.gltf`/`.glb` path to exercise the importer
/// against a production file. No-ops (and stays green) when unset.
#[test]
fn real_file_smoke_test() {
    let Ok(path) = std::env::var("ACACIA_TEST_GLTF") else {
        return;
    };
    let imported = import_path(Path::new(&path)).expect("real glTF import should succeed");
    assert!(!imported.result.outputs.is_empty());
}

// -- decoded geometry, skeletons, and clips (mesh feature) -------------------

#[cfg(feature = "mesh")]
mod mesh_feature {
    use super::*;
    use acacia_animation::Skeleton;
    use acacia_loader::{AssetLoader as _, LoadContext};
    use acacia_mesh::{Mesh, MeshLoader};

    fn decode_mesh(output: &ImportOutput) -> Mesh {
        let bytes = fs::read(&output.output_path).unwrap();
        let mut ctx = LoadContext::new(AssetId::new());
        MeshLoader.load(&bytes, &mut ctx).unwrap()
    }

    fn mesh_outputs(result: &ImportResult) -> Vec<&ImportOutput> {
        result
            .outputs
            .iter()
            .filter(|output| {
                output.type_name == "Mesh"
                    && output
                        .subasset
                        .as_deref()
                        .map(|label| label.starts_with("mesh/"))
                        .unwrap_or(true)
            })
            .collect()
    }

    #[test]
    fn triangle_primary_mesh_geometry() {
        let imported = import_bytes("triangle.glb", &triangle_glb());
        let primary = &imported.result.outputs[0];
        assert_eq!(primary.subasset, None);
        assert_eq!(primary.type_name, "Mesh");

        let mesh = decode_mesh(primary);
        assert_eq!(mesh.positions.len(), 3);
        assert_eq!(mesh.indices.len(), 3);
    }

    #[test]
    fn two_primitives_emit_two_mesh_assets() {
        let imported = import_bytes("quads.glb", &two_primitive_glb());
        let meshes = mesh_outputs(&imported.result);
        assert_eq!(meshes.len(), 2, "expected one mesh asset per primitive");
        for output in meshes {
            assert_eq!(decode_mesh(output).indices.len(), 3);
        }
    }

    #[test]
    fn box_vertex_colors_decodes_with_colors() {
        let imported = import_path(&fixtures_dir().join("BoxVertexColors.glb"))
            .expect("BoxVertexColors import");
        let meshes = mesh_outputs(&imported.result);
        assert_eq!(meshes.len(), 1);
        let mesh = decode_mesh(meshes[0]);
        // A unit box: 24 split corner vertices, 12 triangles.
        assert_eq!(mesh.positions.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
        assert!(!mesh.colors.is_empty(), "COLOR_0 should survive import");
    }

    #[test]
    fn simple_skin_emits_skeleton_and_clip() {
        let imported = import_path(&fixtures_dir().join("SimpleSkinEmbedded.gltf"))
            .expect("SimpleSkin import");

        let skeleton: Skeleton = bincode::deserialize(
            &fs::read(&by_subasset(&imported.result, "skeleton.acskeleton").output_path).unwrap(),
        )
        .unwrap();
        assert_eq!(skeleton.bone_count, 2, "SimpleSkin has two joints");

        // A skin and at least one animation clip are emitted.
        assert!(imported
            .result
            .outputs
            .iter()
            .any(|output| output.type_name == "Skin"));
        assert!(imported
            .result
            .outputs
            .iter()
            .any(|output| output.type_name == "AnimationClip3D"));
    }
}
