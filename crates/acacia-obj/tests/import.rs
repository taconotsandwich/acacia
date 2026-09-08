//! Integration tests for the ufbx-backed [`ObjImporter`].
//!
//! These drive `ObjImporter::import` end to end over the hand-authored
//! `cube.obj` / `cube.mtl` fixtures and assert on the emitted asset set: the
//! per-`usemtl` material split, material TOML colors, the diffuse texture emitted
//! through the passthrough encoder, the registered input files (`.mtl` +
//! texture), the object/group node structure, and (under the `mesh` feature) the
//! decoded per-material geometry.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{ImportAnalyzeRequest, ImportOutput, ImportResult, Importer};
use acacia_core::AssetId;
use acacia_import_test_support::test_execute_request;
use acacia_node::NodeFile;
use acacia_obj::ObjImporter;
use tempfile::TempDir;

const EPS: f32 = 1e-4;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// An imported fixture. `_cache` keeps the on-disk output directory alive for
/// the duration of the assertions (outputs are written as files).
struct Imported {
    result: ImportResult,
    source_inputs: Vec<PathBuf>,
    _cache: TempDir,
}

fn import_obj(name: &str) -> Imported {
    import_obj_with_settings(
        name,
        acacia_model_import::model_import_settings_schema(acacia_obj::model_import_capabilities())
            .defaults(),
    )
}

fn import_obj_with_settings(name: &str, settings: acacia_asset::ImporterSettings) -> Imported {
    let source = fixtures_dir().join(name);
    let cache = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let source_key = acacia_asset::AssetKey::project(format!("assets/{name}")).unwrap();
    let request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy().into_owned(),
        fixtures_dir().to_string_lossy().into_owned(),
        settings,
        acacia_asset::ImportTarget::default(),
        [(source_key, asset_id)].into_iter().collect(),
    )
    .unwrap();
    let analysis = ObjImporter.analyze(&request).expect("analyze fixture");
    let ctx = test_execute_request(&ObjImporter, &request, &analysis, cache.path());
    let result = ObjImporter
        .execute(&ctx, &mut ())
        .expect("fixture import should succeed");
    Imported {
        result,
        source_inputs: analysis.source_inputs().to_vec(),
        _cache: cache,
    }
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

fn assert_close(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "length mismatch");
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < EPS, "expected {expected:?}, got {actual:?}");
    }
}

fn node_file(output: &ImportOutput) -> NodeFile {
    let bytes = fs::read(&output.output_path).unwrap();
    let file = acacia_node::binary::read_binary(&bytes).unwrap();
    acacia_node::load::resolve_typed_node_dimensions(&file).unwrap();
    file
}

fn find_node<'a>(file: &'a NodeFile, name: &str) -> &'a acacia_node::NodeData {
    file.nodes
        .iter()
        .find(|node| node.name == name.into())
        .unwrap_or_else(|| panic!("missing node {name}"))
}

fn input_files_has(inputs: &[PathBuf], file_name: &str) -> bool {
    inputs
        .iter()
        .any(|path| path.file_name().and_then(|n| n.to_str()) == Some(file_name))
}

// -- materials, texture, and registered inputs -------------------------------

#[test]
fn obj_materials_texture_and_inputs() {
    let Imported {
        result,
        source_inputs,
        _cache,
    } = import_obj("cube.obj");

    // Two `usemtl` groups -> two PBR materials carrying their Kd diffuse color.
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

    // The diffuse texture is emitted as a passthrough sub-asset (raw PNG bytes,
    // extension chosen from the source name), and the red material references it.
    let texture = by_subasset(&result, "texture/0.png");
    assert_eq!(texture.type_name, "acacia.image.texture");
    let texture_bytes = fs::read(&texture.output_path).unwrap();
    let fixture_png = fs::read(fixtures_dir().join("red_diffuse.png")).unwrap();
    assert_eq!(
        texture_bytes, fixture_png,
        "passthrough must write the source PNG bytes verbatim"
    );
    assert_eq!(
        red.get("albedo_texture").and_then(|v| v.as_str()),
        Some(texture.asset_id.to_string().as_str()),
        "red material must reference the emitted texture id"
    );
    let sampler = red
        .get("base_color_sampler")
        .and_then(|value| value.as_table())
        .expect("OBJ diffuse sampler");
    assert_eq!(
        sampler.get("wrap_u").and_then(|value| value.as_str()),
        Some("repeat")
    );
    assert_eq!(
        sampler.get("wrap_v").and_then(|value| value.as_str()),
        Some("repeat")
    );
    assert_eq!(
        sampler.get("mag").and_then(|value| value.as_str()),
        Some("linear")
    );
    assert!(
        !blue.contains_key("albedo_texture"),
        "the color-only material has no diffuse map"
    );

    // The `.mtl` library and texture image are both declared source inputs, so
    // editing either triggers a reimport.
    assert!(
        input_files_has(&source_inputs, "cube.mtl"),
        "mtl must be registered as a source input: {source_inputs:?}"
    );
    assert!(
        input_files_has(&source_inputs, "red_diffuse.png"),
        "texture must be registered as a source input: {source_inputs:?}"
    );

    // The set `import` registers must equal what `analyze` reports up
    // front (via `obj_model_input_files`), so the pre-flight and post-import
    // source identities agree and the importer does not re-run on every pass.
    let mut registered = source_inputs.clone();
    registered.sort();
    let asset_root = fixtures_dir()
        .canonicalize()
        .expect("canonical fixture root");
    let mut declared = acacia_obj::obj_model_input_files(&asset_root.join("cube.obj"), &asset_root)
        .expect("load OBJ inputs");
    declared.sort();
    assert_eq!(
        declared, registered,
        "analyze must equal the set import registers"
    );
}

// -- object/group structure -> node hierarchy --------------------------------

#[test]
fn obj_node_structure() {
    let Imported { result, _cache, .. } = import_obj("cube.obj");

    let node_output = by_subasset(&result, "node.acacia");
    assert_eq!(node_output.type_name, "acacia.node.nodeasset");
    let file = node_file(node_output);

    // Synthesized root (named after the source stem) -> the object node ->
    // one child per material split.
    assert_eq!(file.nodes.len(), 4);
    let root = &file.nodes[0];
    assert_eq!(root.parent, None);
    assert_eq!(root.name, "cube".into());

    let object = find_node(&file, "CubeObject");
    assert_eq!(object.parent, Some(root.id));

    let slot0 = find_node(&file, "CubeObject Material 0");
    let slot1 = find_node(&file, "CubeObject Material 1");
    assert_eq!(slot0.parent, Some(object.id));
    assert_eq!(slot1.parent, Some(object.id));
}

#[test]
fn selected_catalog_pipeline_is_applied() {
    let mut values =
        acacia_model_import::model_import_settings_schema(acacia_obj::model_import_capabilities())
            .defaults()
            .values()
            .clone();
    values.insert(
        "material_pipeline".to_string(),
        acacia_asset::ImporterSettingValue::String("unlit".to_string()),
    );
    let settings = acacia_asset::ImporterSettings::new(values).unwrap();

    let Imported { result, _cache, .. } = import_obj_with_settings("cube.obj", settings);
    let materials = result
        .outputs
        .iter()
        .filter(|output| output.type_name == "acacia.material.unlitmaterial")
        .map(read_table)
        .collect::<Vec<_>>();
    assert_eq!(materials.len(), 2);
    assert!(materials.iter().all(|material| {
        material.get("type").and_then(acacia_binary::Value::as_str)
            == Some("acacia.material.unlitmaterial")
    }));
}

// -- mesh-feature: decoded per-material geometry -----------------------------

#[cfg(feature = "mesh")]
mod mesh_feature {
    use super::*;
    use acacia_loader::{AssetLoader as _, LoadContext};
    use acacia_mesh::{Mesh, MeshLoader};

    fn mesh_outputs(result: &ImportResult) -> Vec<&ImportOutput> {
        result
            .outputs
            .iter()
            .filter(|output| {
                output.type_name == "acacia.mesh.mesh"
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

    fn contains_position(mesh: &Mesh, target: [f32; 3]) -> bool {
        mesh.positions
            .iter()
            .any(|p| (0..3).all(|axis| (p[axis] - target[axis]).abs() < EPS))
    }

    #[test]
    fn obj_splits_into_two_mesh_assets() {
        let Imported { result, _cache, .. } = import_obj("cube.obj");

        // Mesh 0 is primary; both materials become sub-assets.
        assert_eq!(result.outputs[0].type_name, "acacia.mesh.mesh");

        let meshes = mesh_outputs(&result);
        assert_eq!(
            meshes.len(),
            2,
            "expected one mesh asset per material group"
        );

        // Three quads per group -> 6 triangles -> 18 corner indices.
        for output in &meshes {
            assert_eq!(decode_mesh(output).indices.len(), 18);
        }

        // Geometry stays in object space (AdjustTransforms), so the authored
        // unit-cube corners round-trip. Every cube corner appears in one of the
        // two splits.
        let decoded: Vec<Mesh> = meshes.iter().map(|o| decode_mesh(o)).collect();
        for corner in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]] {
            assert!(
                decoded.iter().any(|mesh| contains_position(mesh, corner)),
                "cube corner {corner:?} missing from both splits"
            );
        }
    }
}
