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

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{ImportAnalyzeRequest, ImportExecuteRequest, ImportOutput, ImportResult, Importer};
use acacia_core::AssetId;
use acacia_fbx::FbxImporter;
use acacia_import_test_support::test_execute_request;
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

fn import_context_with_settings(
    asset_id: AssetId,
    source: &Path,
    cache: &Path,
    settings: acacia_asset::ImporterSettings,
) -> ImportExecuteRequest {
    let request = analyze_request(asset_id, source, settings);
    let analysis = FbxImporter.analyze(&request).unwrap();
    test_execute_request(&FbxImporter, &request, &analysis, cache)
}

fn analyze_request(asset_id: AssetId, source: &Path, settings: acacia_asset::ImporterSettings) -> ImportAnalyzeRequest {
    let source = fs::canonicalize(source).expect("canonical fixture source");
    let file_name = source.file_name().unwrap().to_str().unwrap();
    let source_key = acacia_asset::AssetKey::project(format!("assets/{file_name}")).unwrap();
    ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy().into_owned(),
        source.parent().unwrap().to_string_lossy().into_owned(),
        settings,
        acacia_asset::ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap()
}

fn analyze(source: &Path) -> acacia_asset::ImportAnalysis {
    let request = analyze_request(
        AssetId::new(),
        source,
        acacia_model_import::model_import_settings_schema(acacia_fbx::model_import_capabilities(true)).defaults(),
    );
    FbxImporter.analyze(&request).unwrap()
}

fn import_path(source: &Path) -> Imported {
    import_path_with_settings(
        source,
        acacia_model_import::model_import_settings_schema(acacia_fbx::model_import_capabilities(true)).defaults(),
    )
}

fn import_path_with_settings(source: &Path, settings: acacia_asset::ImporterSettings) -> Imported {
    let cache = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let ctx = import_context_with_settings(asset_id, source, cache.path(), settings);
    let result = FbxImporter
        .execute(&ctx, &mut ())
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

/// Decode a compiled `.acaciadata` artifact the way the runtime loaders do.
fn read_table(output: &ImportOutput) -> acacia_binary::Table {
    let bytes = fs::read(&output.output_path).unwrap();
    match acacia_binary::binary_value::decode(&bytes).unwrap() {
        acacia_binary::Value::Table(table) => table,
        other => panic!("{} is not a table: {other:?}", output.output_path),
    }
}

/// Every emitted PBR material, regardless of which one owns the primary id
/// under the current feature set.
fn material_tables(result: &ImportResult) -> Vec<acacia_binary::Table> {
    result
        .outputs
        .iter()
        .filter(|output| output.type_name == "acacia.material.pbrmaterial")
        .map(read_table)
        .collect()
}

fn floats(table: &acacia_binary::Table, key: &str) -> Vec<f32> {
    table
        .get(key)
        .and_then(|value| value.as_array())
        .unwrap_or_else(|| panic!("material key {key} is not an array"))
        .iter()
        .map(|value| value.as_float().unwrap() as f32)
        .collect()
}

fn scalar(table: &acacia_binary::Table, key: &str) -> f32 {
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
    let bytes = fs::read(&output.output_path).unwrap();
    let file = acacia_node::binary::read::read_binary(&bytes).unwrap();
    acacia_node::load::validation::resolve_typed_node_dimensions(&file).unwrap();
    file
}

fn find_node<'a>(file: &'a NodeFile, name: &str) -> &'a acacia_node::NodeData {
    file.nodes
        .iter()
        .find(|node| node.name == name.into())
        .unwrap_or_else(|| panic!("missing node {name}"))
}

#[cfg(all(feature = "mesh", feature = "animation"))]
#[test]
fn default_blend_shape_weight_is_emitted_on_the_mesh_node() {
    use acacia_api_desc::{DescriptorKey, FieldId};

    let Imported { result, _cache, .. } = import_fixture("default_morph.fbx");
    let file = node_file(by_subasset(&result, "node.acacia"));
    let body = find_node(&file, "Body");
    let component_key = DescriptorKey::new("acacia.animation.MorphWeights").unwrap();
    let component = body
        .components
        .get(&component_key.descriptor_id().to_string())
        .and_then(acacia_binary::Value::as_table)
        .expect("Body should carry MorphWeights");
    let fields = component
        .get(acacia_node::file::COMPONENT_FIELDS_FIELD)
        .and_then(acacia_binary::Value::as_table)
        .expect("MorphWeights should carry component fields");
    let weights_field = FieldId::from_component_field(&component_key, "Weights").to_string();
    let weights = fields
        .get(&weights_field)
        .and_then(acacia_binary::Value::as_array)
        .expect("MorphWeights.Weights should be an array");

    assert_eq!(weights.len(), 1);
    let weight = weights[0].as_table().expect("weight entry should be a table");
    assert_eq!(
        weight.get("Name").and_then(acacia_binary::Value::as_str),
        Some("borelo")
    );
    assert_eq!(weight.get("Weight").and_then(acacia_binary::Value::as_float), Some(1.0));

    let morph_output = by_subasset(&result, "morph/0.acaciadata");
    let morph_bytes = fs::read(&morph_output.output_path).unwrap();
    let morphs = acacia_animation3d::asset_codec::decode::<acacia_animation3d::MorphTargetData>(&morph_bytes)
        .expect("decode morph target data");
    let targets = acacia_animation3d::engine::morph_target_data_targets(&morphs);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].name, "borelo");
    assert_eq!(targets[0].default_weight, 1.0);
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
        Some("acacia.material.pbrmaterial")
    );
    // The file's linear 0.8 and 0.1, encoded in sRGB.
    assert_close(
        &floats(material, "base_color"),
        &[0.906_331_8, 0.349_190_2, 0.349_190_2, 1.0],
    );
    assert!((scalar(material, "metallic") - 0.0).abs() < EPS);
    assert!((scalar(material, "roughness") - 0.5).abs() < EPS);
    assert_close(&floats(material, "emissive_color"), &[0.0, 0.0, 0.0]);
    assert_eq!(material.get("alpha_mode").and_then(|v| v.as_str()), Some("opaque"));
    // The phong material is single sided, so the key is omitted entirely.
    assert!(!material.contains_key("double_sided"));
}

#[test]
fn cube_node_hierarchy_and_transforms() {
    let Imported { result, _cache, .. } = import_fixture("cube.fbx");

    let node_output = by_subasset(&result, "node.acacia");
    assert_eq!(node_output.type_name, "acacia.node.nodeasset");
    let file = node_file(node_output);

    // Synthesized root plus the pivot Null and the cube mesh node.
    assert_eq!(file.nodes.len(), 3);
    let root = &file.nodes[0];
    assert_eq!(root.parent, None);
    assert_eq!(root.name, "cube".into());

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

    // Both Phong materials keep the light of their diffuse color, linear 0.8
    // and 0.1, encoded in sRGB.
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
    assert_close(
        &floats(red, "base_color"),
        &[0.906_331_8, 0.349_190_2, 0.349_190_2, 1.0],
    );
    assert_close(
        &floats(blue, "base_color"),
        &[0.349_190_2, 0.349_190_2, 0.906_331_8, 1.0],
    );

    // The node file splits the mesh into a parent node with one child per slot.
    let file = node_file(by_subasset(&result, "node.acacia"));
    assert_eq!(file.nodes.len(), 4);
    let cube = find_node(&file, "Cube");
    let slot0 = find_node(&file, "Cube Material 0");
    let slot1 = find_node(&file, "Cube Material 1");
    assert_eq!(slot0.parent, Some(cube.id));
    assert_eq!(slot1.parent, Some(cube.id));
}

// -- settings ---------------------------------------------------------------

#[test]
fn selected_catalog_scale_is_applied() {
    let model = fixtures_dir().join("cube.fbx");
    let mut values = acacia_model_import::model_import_settings_schema(acacia_fbx::model_import_capabilities(true))
        .defaults()
        .values()
        .clone();
    values.insert("scale".to_string(), acacia_binary::Value::Float(2.0));
    let settings = acacia_asset::ImporterSettings::new(values).unwrap();

    let Imported { result, _cache, .. } = import_path_with_settings(&model, settings);
    let file = node_file(by_subasset(&result, "node.acacia"));
    let pivot = find_node(&file, "Pivot");
    let pivot_transform = pivot.transform_3d.as_ref().unwrap();
    assert_close(&pivot_transform.position, &[0.2, 0.4, 0.6]);
    assert_close(&pivot_transform.scale, &[0.02, 0.02, 0.02]);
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
        .filter(|output| output.type_name == "acacia.animation3d.animationclip3d")
        .count();
    assert_eq!(clip_count, 2);

    // The graph depends on exactly the skeleton and clip 0 (in that order).
    let graph = by_subasset(&result, "animation/graph.acaciadata");
    assert_eq!(graph.type_name, "acacia.animation3d.animationgraph");
    assert_eq!(graph.dependencies.len(), 2);
    let clip0 = AssetId::subasset(asset_id, "animation/0.acaciadata");
    assert_eq!(graph.dependencies[1], clip0);
}

#[test]
#[cfg(feature = "animation")]
fn unskinned_node_animation_emits_controller_clip_and_target() {
    use acacia_animation3d::{AnimationClip3D, Skeleton3D};

    let Imported { result, _cache, .. } = import_fixture("unskinned_animated.fbx");
    let skeleton_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.animation3d.skeleton")
        .expect("synthetic animation skeleton");
    let skeleton: Skeleton3D =
        acacia_animation3d::asset_codec::decode(&fs::read(&skeleton_output.output_path).unwrap()).unwrap();
    assert_eq!(acacia_animation3d::engine::skeleton_bone_count(&skeleton), 1);
    assert_eq!(
        acacia_animation3d::engine::skeleton_bone_names(&skeleton),
        &["AnimatedNode".to_string()]
    );
    assert_close(
        &acacia_animation3d::engine::skeleton_rest_pose(&skeleton)[0]
            .scale
            .to_array(),
        &[2.0, 3.0, 4.0],
    );

    let clip_output = result
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.animation3d.animationclip3d")
        .expect("node animation clip");
    let clip: AnimationClip3D =
        acacia_animation3d::asset_codec::decode(&fs::read(&clip_output.output_path).unwrap()).unwrap();
    let tracks = acacia_animation3d::engine::clip_tracks(&clip).resident().unwrap();
    assert_eq!(tracks.bones.len(), 1);
    assert_eq!(tracks.bones[0].bone_index, 0);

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
        "acacia.animation3d.skeleton"
            | "acacia.animation3d.skin"
            | "acacia.animation3d.animationclip3d"
            | "acacia.animation3d.animationgraph"
            | "acacia.animation3d.morphtargetdata"
    )));
}

// -- dirty tracking: external textures are declared source inputs ------------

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

    assert_eq!(sampler.get("wrap_u").and_then(|value| value.as_str()), Some("clamp"));
    assert_eq!(sampler.get("wrap_v").and_then(|value| value.as_str()), Some("repeat"));
    assert_eq!(sampler.get("mag").and_then(|value| value.as_str()), Some("linear"));
    assert_eq!(sampler.get("min").and_then(|value| value.as_str()), Some("linear"));
    assert_eq!(sampler.get("mip").and_then(|value| value.as_str()), Some("linear"));
    assert!((scalar(&tables[0], "specular") - 0.6).abs() < EPS);
    assert_close(&floats(&tables[0], "specular_color"), &[0.9, 0.8, 0.7]);
    assert_close(&floats(&tables[0], "tiling"), &[0.5, 0.5]);
    assert_close(&floats(&tables[0], "offset"), &[0.01674682, 0.72099364]);
    assert!((scalar(&tables[0], "uv_rotation") - std::f32::consts::FRAC_PI_6).abs() < EPS);
}

/// The external texture an FBX references is registered as an import input, and
/// the set `import` registers is exactly what `analyze` reports up front
/// (via `fbx_model_input_files`), so analysis and execution agree and the
/// importer does not re-run on every pass.
#[test]
fn fbx_external_texture_is_tracked_by_analysis() {
    let (dir, model, texture) = stage_textured_fbx();
    let asset_root = fs::canonicalize(dir.path()).expect("canonical asset root");
    let model = fs::canonicalize(model).expect("canonical model");
    let texture = fs::canonicalize(texture).expect("canonical texture");

    let mut registered = analyze(&model).source_inputs().to_vec();
    registered.sort();
    assert!(
        registered.contains(&texture),
        "external texture must be a registered input: {registered:?}"
    );

    let mut declared = acacia_fbx::fbx_model_input_files(&model, &asset_root).expect("load FBX inputs");
    declared.sort();
    assert_eq!(declared, registered, "analyze must equal the set import registers");
}

#[test]
fn fbx_analysis_declares_external_texture_source() {
    let (dir, model, texture) = stage_textured_fbx();
    let texture = fs::canonicalize(texture).expect("canonical texture");

    let analysis = analyze(&model);
    assert!(
        analysis.source_inputs().contains(&texture),
        "texture must be declared as a source input: {:?}",
        analysis.source_inputs()
    );
    let _ = &dir;
}

#[test]
fn fbx_analysis_rejects_external_texture_outside_asset_root() {
    let project = tempfile::tempdir().unwrap();
    let asset_root = project.path().join("assets");
    fs::create_dir(&asset_root).unwrap();
    let model = asset_root.join("model.fbx");
    let fixture = fs::read_to_string(fixtures_dir().join("textured.fbx"))
        .unwrap()
        .replace("textures/wood.png", "../outside.png");
    fs::write(&model, fixture).unwrap();
    fs::copy(
        fixtures_dir().join("red_diffuse.png"),
        project.path().join("outside.png"),
    )
    .unwrap();

    let request = analyze_request(
        AssetId::new(),
        &model,
        acacia_model_import::model_import_settings_schema(acacia_fbx::model_import_capabilities(true)).defaults(),
    );
    let error = FbxImporter
        .analyze(&request)
        .expect_err("external texture must remain inside the asset root");
    assert!(error.to_string().contains("outside model asset root"));
}

// -- opt-in real-file smoke test ---------------------------------------------

/// Set `ACACIA_TEST_FBX` to a real `.fbx` path to exercise the importer against
/// a production file.
#[test]
#[ignore = "requires an external production FBX fixture in ACACIA_TEST_FBX"]
fn real_file_smoke_test() {
    let path = std::env::var("ACACIA_TEST_FBX").expect("ACACIA_TEST_FBX must name an external production FBX fixture");
    let Imported { result, _cache, .. } = import_path(Path::new(&path));
    assert!(!result.outputs.is_empty(), "real FBX produced no outputs: {path}");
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
        assert_eq!(primary.type_name, "acacia.material.pbrmaterial");
    }

    #[test]
    #[cfg(feature = "animation")]
    fn skinned_primary_is_the_skeleton() {
        // No geometry is emitted, so the skeleton owns the primary id.
        let Imported { result, _cache, .. } = import_fixture("skinned.fbx");
        let primary = &result.outputs[0];
        assert_eq!(primary.subasset, None);
        assert_eq!(primary.type_name, "acacia.animation3d.skeleton");
    }
}

// -- mesh-feature: decoded geometry, skins, and clips ------------------------

#[cfg(feature = "mesh")]
mod mesh_feature;
