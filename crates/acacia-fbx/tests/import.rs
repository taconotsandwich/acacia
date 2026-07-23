//! Integration tests for the ufbx-backed [`FbxImporter`].
//!
//! These drive `FbxImporter::import` end to end over hand-authored ASCII FBX
//! fixtures and assert on the emitted asset set: material TOML, node hierarchy
//! and transforms, per-material mesh splits, and (under the `mesh` feature)
//! decoded geometry, skeletons, skins, and animation clips.
//!
//! The fixtures are ASCII FBX 7.4 so they are readable and diffable. ufbx bakes
//! the axis/unit conversion into node transforms (`AdjustTransforms`), so a
//! centimetre-unit fixture (`UnitScaleFactor = 1`) imported to metres carries a
//! 0.01 scale on the top node; the assertions use the post-normalization values.
//!
//! Which asset owns the primary id shifts with the `mesh` feature (a mesh when
//! geometry is emitted, otherwise the skeleton or first material), so the
//! feature-independent tests locate outputs by role rather than by position and
//! the primary-position claims live in feature-gated tests.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{ImportExecuteRequest, ImportOutput, ImportResult, Importer};
use acacia_core::AssetId;
use acacia_fbx::FbxImporter;
use acacia_node::NodeFile;
use tempfile::TempDir;

const EPS: f32 = 1e-4;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// An imported fixture. `_cache` keeps the on-disk output directory alive for
/// the duration of the assertions (outputs are written as files).
struct Imported {
    #[cfg(feature = "animation")]
    asset_id: AssetId,
    result: ImportResult,
    _cache: TempDir,
}

fn import_context(asset_id: AssetId, source: &Path, cache: &Path) -> ImportExecuteRequest {
    let file_name = source.file_name().unwrap().to_str().unwrap();
    let source_key = acacia_asset::AssetKey::project(format!("assets/{file_name}")).unwrap();
    ImportExecuteRequest::new(
        asset_id,
        source.to_string_lossy().into_owned(),
        cache.to_string_lossy().into_owned(),
        source.parent().unwrap().to_string_lossy().into_owned(),
        source_key.clone(),
        [(source_key, asset_id)].into_iter().collect(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::default(),
    )
    .unwrap()
}

fn analyze(source: &Path) -> acacia_asset::ImportAnalysis {
    FbxImporter
        .analyze(&acacia_asset::ImportAnalyzeRequest {
            source_path: source.to_string_lossy().into_owned(),
            asset_dir: source.parent().unwrap().to_string_lossy().into_owned(),
            settings: acacia_asset::ImporterSettings::empty(),
            target: acacia_asset::ImportTarget::default(),
        })
        .unwrap()
}

fn import_path(source: &Path) -> Imported {
    let cache = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let mut ctx = import_context(asset_id, source, cache.path());
    let result = FbxImporter
        .execute(&mut ctx)
        .expect("fixture import should succeed");
    Imported {
        #[cfg(feature = "animation")]
        asset_id,
        result,
        _cache: cache,
    }
}

fn import_fixture(name: &str) -> Imported {
    import_path(&fixtures_dir().join(name))
}

fn by_subasset<'a>(result: &'a ImportResult, label: &str) -> &'a ImportOutput {
    result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing output {label}"))
}

fn read_table(output: &ImportOutput) -> toml::Table {
    let text = fs::read_to_string(&output.output_path).unwrap();
    toml::from_str(&text).unwrap()
}

/// Every emitted PBR material's TOML, regardless of which one owns the primary
/// id under the current feature set.
fn material_tables(result: &ImportResult) -> Vec<toml::Table> {
    result
        .outputs
        .iter()
        .filter(|output| output.type_name == "PbrMaterial")
        .map(read_table)
        .collect()
}

fn floats(table: &toml::Table, key: &str) -> Vec<f32> {
    table
        .get(key)
        .and_then(|value| value.as_array())
        .unwrap_or_else(|| panic!("material key {key} is not an array"))
        .iter()
        .map(|value| value.as_float().unwrap() as f32)
        .collect()
}

fn scalar(table: &toml::Table, key: &str) -> f32 {
    table
        .get(key)
        .and_then(|value| value.as_float())
        .unwrap_or_else(|| panic!("material key {key} is not a float")) as f32
}

fn assert_close(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "length mismatch");
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < EPS, "expected {expected:?}, got {actual:?}");
    }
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

// -- cube: simple mesh + PBR material + non-identity 2-node hierarchy --------

#[test]
fn cube_material_values() {
    let Imported { result, _cache, .. } = import_fixture("cube.fbx");

    let tables = material_tables(&result);
    assert_eq!(tables.len(), 1);
    let material = &tables[0];
    assert_eq!(
        material.get("type").and_then(|v| v.as_str()),
        Some("acacia.material.pbr")
    );
    assert_close(&floats(material, "base_color"), &[0.8, 0.1, 0.1, 1.0]);
    assert!((scalar(material, "metallic") - 0.0).abs() < EPS);
    assert!((scalar(material, "roughness") - 0.5).abs() < EPS);
    assert_close(&floats(material, "emissive_color"), &[0.0, 0.0, 0.0]);
    assert_eq!(
        material.get("alpha_mode").and_then(|v| v.as_str()),
        Some("opaque")
    );
    // The phong material is single sided, so the key is omitted entirely.
    assert!(!material.contains_key("double_sided"));
}

#[test]
fn cube_node_hierarchy_and_transforms() {
    let Imported { result, _cache, .. } = import_fixture("cube.fbx");

    let node_output = by_subasset(&result, "node.acacia");
    assert_eq!(node_output.type_name, "Node");
    let file = node_file(node_output);

    // Synthesized root plus the pivot Null and the cube mesh node.
    assert_eq!(file.nodes.len(), 3);
    let root = &file.nodes[0];
    assert_eq!(root.parent, None);
    assert_eq!(root.name, "cube");

    let pivot = find_node(&file, "Pivot");
    let cube = find_node(&file, "Cube");
    assert_eq!(pivot.parent, Some(root.id));
    assert_eq!(cube.parent, Some(pivot.id));

    // UnitScaleFactor = 1 (cm) imported to metres bakes 0.01 into the top node:
    // the authored translation (10, 20, 30) becomes (0.1, 0.2, 0.3) and the
    // scale becomes 0.01, while the cube keeps its local (1, 0, 0) offset.
    let pivot_t = pivot.transform_3d.as_ref().unwrap();
    assert_close(&pivot_t.position, &[0.1, 0.2, 0.3]);
    assert_close(&pivot_t.scale, &[0.01, 0.01, 0.01]);
    let cube_t = cube.transform_3d.as_ref().unwrap();
    assert_close(&cube_t.position, &[1.0, 0.0, 0.0]);
    assert_close(&cube_t.scale, &[1.0, 1.0, 1.0]);
}

// -- multi-material: one mesh, two slots -> two materials + node split -------

#[test]
fn multi_material_materials_and_node_split() {
    let Imported { result, _cache, .. } = import_fixture("multi_material.fbx");

    // Both Phong materials round-trip their diffuse color.
    let tables = material_tables(&result);
    assert_eq!(tables.len(), 2);
    let red = tables
        .iter()
        .find(|t| floats(t, "base_color")[0] > 0.5)
        .expect("red material");
    let blue = tables
        .iter()
        .find(|t| floats(t, "base_color")[2] > 0.5)
        .expect("blue material");
    assert_close(&floats(red, "base_color"), &[0.8, 0.1, 0.1, 1.0]);
    assert_close(&floats(blue, "base_color"), &[0.1, 0.1, 0.8, 1.0]);

    // The node file splits the mesh into a parent node with one child per slot.
    let file = node_file(by_subasset(&result, "node.acacia"));
    assert_eq!(file.nodes.len(), 4);
    let cube = find_node(&file, "Cube");
    let slot0 = find_node(&file, "Cube Material 0");
    let slot1 = find_node(&file, "Cube Material 1");
    assert_eq!(slot0.parent, Some(cube.id));
    assert_eq!(slot1.parent, Some(cube.id));
}

// -- settings: a .fbximport sidecar override is honored ----------------------

#[test]
fn sidecar_material_override_is_applied() {
    // Copy the cube next to a sidecar so the override resolves for this source.
    let dir = tempfile::tempdir().unwrap();
    let model = dir.path().join("model.fbx");
    fs::copy(fixtures_dir().join("cube.fbx"), &model).unwrap();
    fs::write(
        dir.path().join("model.fbximport"),
        r#"
[materials.CubeRed]
base_color = [0.2, 0.9, 0.3, 1.0]
metallic = 0.5
roughness = 0.4
double_sided = true
"#,
    )
    .unwrap();

    let Imported { result, _cache, .. } = import_path(&model);
    let tables = material_tables(&result);
    assert_eq!(tables.len(), 1);
    let material = &tables[0];
    assert_close(&floats(material, "base_color"), &[0.2, 0.9, 0.3, 1.0]);
    assert!((scalar(material, "metallic") - 0.5).abs() < EPS);
    assert!((scalar(material, "roughness") - 0.4).abs() < EPS);
    assert_eq!(
        material.get("double_sided").and_then(|v| v.as_bool()),
        Some(true)
    );
}

// -- skinned: two animation takes -> two clips, graph wires clip 0 -----------

#[test]
#[cfg(feature = "animation")]
fn skinned_two_clips_and_graph_wiring() {
    let Imported {
        asset_id,
        result,
        _cache,
    } = import_fixture("skinned.fbx");

    let clip_count = result
        .outputs
        .iter()
        .filter(|output| output.type_name == "AnimationClip3D")
        .count();
    assert_eq!(clip_count, 2);

    // The graph depends on exactly the skeleton and clip 0 (in that order).
    let graph = by_subasset(&result, "animation/0.acanimgraph");
    assert_eq!(graph.type_name, "AnimationGraph");
    assert_eq!(graph.dependencies.len(), 2);
    let clip0 = AssetId::subasset(asset_id, "animation/0.animclip");
    assert_eq!(graph.dependencies[1], clip0);
}

#[test]
#[cfg(feature = "animation")]
fn unskinned_node_animation_emits_controller_clip_and_target() {
    use acacia_animation::{AnimationClip3D, Skeleton};

    let Imported { result, _cache, .. } = import_fixture("unskinned_animated.fbx");
    let skeleton_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "Skeleton")
        .expect("synthetic animation skeleton");
    let skeleton: Skeleton =
        bincode::deserialize(&fs::read(&skeleton_output.output_path).unwrap()).unwrap();
    assert_eq!(skeleton.bone_count, 1);
    assert_eq!(skeleton.bone_names, vec!["AnimatedNode"]);
    assert_close(&skeleton.rest_pose[0].scale.to_array(), &[2.0, 3.0, 4.0]);

    let clip_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "AnimationClip3D")
        .expect("node animation clip");
    let clip: AnimationClip3D =
        bincode::deserialize(&fs::read(&clip_output.output_path).unwrap()).unwrap();
    assert_eq!(clip.tracks.len(), 1);
    assert_eq!(clip.tracks[0].bone_index, 0);

    let file = node_file(by_subasset(&result, "node.acacia"));
    assert!(
        !file.nodes[0].components.is_empty(),
        "the generated root must own the controller stack"
    );
    assert!(
        !find_node(&file, "AnimatedNode").components.is_empty(),
        "the animated node must carry its transform target"
    );
}

#[test]
#[cfg(not(feature = "animation"))]
fn skinned_import_omits_animation_assets() {
    let Imported { result, _cache, .. } = import_fixture("skinned.fbx");
    assert!(result.outputs.iter().all(|output| !matches!(
        output.type_name.as_str(),
        "Skeleton" | "Skin" | "AnimationClip3D" | "AnimationGraph" | "MorphTargetData"
    )));
}

// -- dirty-tracking: external textures feed the input fingerprint ------------

/// Stage `textured.fbx` next to a real external texture so the reference
/// resolves to a readable sibling file.
fn stage_textured_fbx() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let model = dir.path().join("model.fbx");
    fs::copy(fixtures_dir().join("textured.fbx"), &model).unwrap();
    let textures = dir.path().join("textures");
    fs::create_dir_all(&textures).unwrap();
    let texture = textures.join("wood.png");
    fs::copy(fixtures_dir().join("red_diffuse.png"), &texture).unwrap();
    (dir, model, texture)
}

#[test]
fn fbx_texture_wrap_modes_are_emitted_as_material_sampler() {
    let (_dir, model, _texture) = stage_textured_fbx();
    let Imported { result, _cache, .. } = import_path(&model);
    let tables = material_tables(&result);
    assert_eq!(tables.len(), 1);
    let sampler = tables[0]
        .get("base_color_sampler")
        .and_then(|value| value.as_table())
        .expect("base_color_sampler table");

    assert_eq!(
        sampler.get("wrap_u").and_then(|value| value.as_str()),
        Some("clamp")
    );
    assert_eq!(
        sampler.get("wrap_v").and_then(|value| value.as_str()),
        Some("repeat")
    );
    assert_eq!(
        sampler.get("mag").and_then(|value| value.as_str()),
        Some("linear")
    );
    assert_eq!(
        sampler.get("min").and_then(|value| value.as_str()),
        Some("linear")
    );
    assert_eq!(
        sampler.get("mip").and_then(|value| value.as_str()),
        Some("linear")
    );
    assert!((scalar(&tables[0], "specular") - 0.6).abs() < EPS);
    assert_close(&floats(&tables[0], "specular_color"), &[0.9, 0.8, 0.7]);
    assert_close(&floats(&tables[0], "tiling"), &[0.5, 0.5]);
    assert_close(&floats(&tables[0], "offset"), &[-0.23325318, -0.15400635]);
    assert!((scalar(&tables[0], "uv_rotation") + std::f32::consts::FRAC_PI_6).abs() < EPS);
}

/// The external texture an FBX references is registered as an import input, and
/// the set `import` registers is exactly what `analyze` reports up front
/// (via `fbx_model_input_files`), so the pre-flight and post-import fingerprints
/// agree and the importer does not re-run on every pass.
#[test]
fn fbx_external_texture_is_tracked_by_analysis() {
    let (_dir, model, texture) = stage_textured_fbx();

    let mut registered = analyze(&model).fingerprint_inputs().to_vec();
    registered.sort();
    assert!(
        registered.contains(&texture),
        "external texture must be a registered input: {registered:?}"
    );

    let mut declared = acacia_fbx::fbx_model_input_files(&model);
    declared.sort();
    assert_eq!(
        declared, registered,
        "analyze must equal the set import registers"
    );
}

/// `referenced_external_files` surfaces the external texture reference as the
/// import-cli staging path sees it (the raw, source-relative reference string).
#[test]
fn fbx_referenced_external_files_lists_the_texture() {
    let refs = acacia_fbx::referenced_external_files(&fixtures_dir().join("textured.fbx"))
        .expect("scan external files");
    assert!(
        refs.iter().any(|r| r == "textures/wood.png"),
        "external texture reference must be listed: {refs:?}"
    );
}

/// The `.fbximport` sidecar is always fingerprinted and claimed, while the
/// external texture remains a fingerprint-only input.
#[test]
fn fbx_analysis_claims_sidecar_but_not_external_texture() {
    let (dir, model, texture) = stage_textured_fbx();

    let without = acacia_fbx::fbx_model_input_files(&model);
    let sidecar = acacia_fbx::fbx_import_settings_path(&model);
    assert!(
        without.contains(&sidecar),
        "absent sidecar must still be fingerprinted: {without:?}"
    );

    let analysis = analyze(&model);
    assert_eq!(analysis.claimed_sources(), [sidecar]);
    assert!(!analysis.claimed_sources().contains(&texture));
    assert!(
        analysis.fingerprint_inputs().contains(&texture),
        "texture remains fingerprinted: {:?}",
        analysis.fingerprint_inputs()
    );
    let _ = &dir;
}

// -- opt-in real-file smoke test ---------------------------------------------

/// Set `ACACIA_TEST_FBX` to a real `.fbx` path to exercise the importer against
/// a production file. No-ops (and stays green) when the variable is unset.
#[test]
fn real_file_smoke_test() {
    let Ok(path) = std::env::var("ACACIA_TEST_FBX") else {
        return;
    };
    let Imported { result, _cache, .. } = import_path(Path::new(&path));
    assert!(
        !result.outputs.is_empty(),
        "real FBX produced no outputs: {path}"
    );
}

// -- primary-id rule without the mesh feature --------------------------------

#[cfg(not(feature = "mesh"))]
mod no_mesh_feature {
    use super::*;

    #[test]
    fn cube_primary_is_the_material() {
        let Imported { result, _cache, .. } = import_fixture("cube.fbx");
        let primary = &result.outputs[0];
        assert_eq!(primary.subasset, None);
        assert_eq!(primary.type_name, "PbrMaterial");
    }

    #[test]
    #[cfg(feature = "animation")]
    fn skinned_primary_is_the_skeleton() {
        // No geometry is emitted, so the skeleton owns the primary id.
        let Imported { result, _cache, .. } = import_fixture("skinned.fbx");
        let primary = &result.outputs[0];
        assert_eq!(primary.subasset, None);
        assert_eq!(primary.type_name, "Skeleton");
    }
}

// -- mesh-feature: decoded geometry, skins, and clips ------------------------

#[cfg(feature = "mesh")]
mod mesh_feature {
    use super::*;
    #[cfg(feature = "animation")]
    use acacia_animation::{AnimationClip3D, Skeleton, Skin};
    use acacia_loader::{AssetLoader as _, LoadContext};
    use acacia_mesh::{Mesh, MeshLoader};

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

    fn decode_mesh(output: &ImportOutput) -> Mesh {
        let bytes = fs::read(&output.output_path).unwrap();
        let mut ctx = LoadContext::new(AssetId::new());
        MeshLoader.load(&bytes, &mut ctx).unwrap()
    }

    #[test]
    fn cube_primary_mesh_geometry() {
        let Imported { result, _cache, .. } = import_fixture("cube.fbx");

        // Mesh 0 is primary; the material is now a sub-asset.
        let primary = &result.outputs[0];
        assert_eq!(primary.subasset, None);
        assert_eq!(primary.type_name, "Mesh");
        assert_eq!(
            by_subasset(&result, "material/0.acaciadata").type_name,
            "PbrMaterial"
        );

        // One mesh asset (excluding any LOD sub-assets).
        assert_eq!(mesh_outputs(&result).len(), 1);

        let mesh = decode_mesh(primary);
        // Six quads triangulate to 12 triangles = 36 corner indices; each face
        // has its own generated normal, so the eight cube corners split into 24
        // deduplicated vertices.
        assert_eq!(mesh.indices.len(), 36);
        assert_eq!(mesh.positions.len(), 24);
    }

    #[test]
    fn multi_material_splits_into_two_mesh_assets() {
        let Imported { result, _cache, .. } = import_fixture("multi_material.fbx");

        let meshes = mesh_outputs(&result);
        assert_eq!(meshes.len(), 2, "expected one mesh asset per material slot");
        // Three faces each -> 6 triangles -> 18 indices per split.
        for output in meshes {
            assert_eq!(decode_mesh(output).indices.len(), 18);
        }
    }

    #[test]
    #[cfg(feature = "animation")]
    fn skinned_skeleton_skin_and_clips() {
        let Imported {
            asset_id,
            result,
            _cache,
        } = import_fixture("skinned.fbx");

        // Mesh is primary under the mesh feature.
        assert_eq!(result.outputs[0].type_name, "Mesh");

        let skeleton: Skeleton = bincode::deserialize(
            &fs::read(&by_subasset(&result, "skeleton.acskeleton").output_path).unwrap(),
        )
        .unwrap();
        assert_eq!(skeleton.bone_count, 2);
        assert_eq!(skeleton.bone_names, vec!["Root", "Child"]);
        assert_eq!(skeleton.parent_indices, vec![-1, 0]);

        // Two clips with the two takes' durations.
        let clip0: AnimationClip3D = bincode::deserialize(
            &fs::read(&by_subasset(&result, "animation/0.animclip").output_path).unwrap(),
        )
        .unwrap();
        let clip1: AnimationClip3D = bincode::deserialize(
            &fs::read(&by_subasset(&result, "animation/1.animclip").output_path).unwrap(),
        )
        .unwrap();
        assert!(
            (clip0.duration - 1.0).abs() < 1e-3,
            "clip0 dur {}",
            clip0.duration
        );
        assert!(
            (clip1.duration - 0.5).abs() < 1e-3,
            "clip1 dur {}",
            clip1.duration
        );
        assert!(!clip0.tracks.is_empty());

        // The graph wires the skeleton and clip 0.
        let graph = by_subasset(&result, "animation/0.acanimgraph");
        let skeleton_id = AssetId::subasset(asset_id, "skeleton.acskeleton");
        let clip0_id = AssetId::subasset(asset_id, "animation/0.animclip");
        assert_eq!(graph.dependencies, vec![skeleton_id, clip0_id]);

        // The skin's shared vertex (control point 2) is influenced by both bones
        // with weights that renormalize to 0.5 / 0.5, while a corner welded to a
        // single bone stays fully weighted.
        let skin: Skin = bincode::deserialize(
            &fs::read(&by_subasset(&result, "skin/0.acskin").output_path).unwrap(),
        )
        .unwrap();
        assert_eq!(skin.influences.len(), 4);
        let solo = &skin.influences[0];
        assert!((solo.weights[0] - 1.0).abs() < EPS);
        let shared = &skin.influences[2];
        assert_eq!([shared.joints[0], shared.joints[1]], [0, 1]);
        assert!((shared.weights[0] - 0.5).abs() < EPS);
        assert!((shared.weights[1] - 0.5).abs() < EPS);
    }
}
