//! End-to-end coverage for the `import-model` subcommand across every model
//! format it accepts. Each test stages a source and its discovered dependencies
//! under `assets/imported/`, verifies registry-backed importer settings, and
//! confirms that the staged model imports successfully.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::Importer;
use acacia_import::{project_importer_registry, HostPluginRole};
use acacia_import_cli::cmd_import_model;
use acacia_import_cli::import_model::stage_external_model;
use acacia_project::manifest::ProjectManifest;

/// A project directory with every model importer enabled.
fn test_project() -> tempfile::TempDir {
    let project = tempfile::tempdir().expect("project tempdir");
    fs::write(
        project.path().join("acacia.toml"),
        r#"[project]
name = "import-model-test"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-import-gltf", "acacia-import-fbx", "acacia-import-obj", "acacia-animation"]
"#,
    )
    .expect("write manifest");
    project
}

fn fbx_fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-fbx/tests/fixtures")
}

fn obj_fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-obj/tests/fixtures")
}

fn registry_text(project: &Path) -> String {
    fs::read_to_string(project.join("assets.registry")).expect("assets.registry must exist")
}

fn model_settings(project: &Path, registry_path: &str) -> acacia_asset::ImporterSettings {
    let registry =
        acacia_asset::AssetRegistry::from_toml(&registry_text(project)).expect("registry parses");
    registry
        .lookup_by_path(registry_path)
        .unwrap_or_else(|| panic!("model source must be registered at {registry_path}"))
        .importer()
        .expect("model source has an importer binding")
        .settings()
        .clone()
}

fn assert_texture_setting(
    schema: &acacia_asset::ImporterSettingsSchema,
    settings: &acacia_asset::ImporterSettings,
    reference: &str,
    project_key: &str,
) {
    schema
        .validate(settings)
        .expect("persisted model settings are complete");
    let textures = settings
        .get("textures")
        .and_then(acacia_asset::ImporterSettingValue::as_table)
        .expect("model settings contain a textures map");
    assert_eq!(
        textures
            .get(reference)
            .and_then(acacia_asset::ImporterSettingValue::as_str),
        Some(project_key)
    );
}

fn configure_model_scale(project: &Path, staged_path: &Path, registry_path: &str, scale: f64) {
    let mut values = model_settings(project, registry_path).values().clone();
    values.insert(
        "scale".to_string(),
        acacia_asset::ImporterSettingValue::Float(scale),
    );
    let settings = acacia_asset::ImporterSettings::new(values).expect("updated model settings");
    let manifest = ProjectManifest::load(project).expect("load project");
    let packages = manifest
        .resolve_engine_packages()
        .expect("resolve packages");
    let registry =
        project_importer_registry(project, &manifest, HostPluginRole::Client, |package| {
            packages.contains(package)
        })
        .expect("build importer registry");
    let mut pipeline = registry.into_pipeline(
        project.join("assets"),
        acacia_asset::project_import_cache_dir(project),
    );
    pipeline.load_state().expect("load import state");
    pipeline
        .configure_importer_settings(staged_path, settings)
        .expect("configure model scale");
    pipeline.save_state().expect("save import state");
}

#[test]
fn imports_fbx_with_external_texture() {
    let project = test_project();
    let external = tempfile::tempdir().expect("external tempdir");

    // `textured.fbx` references `textures/wood.png`.
    let source = external.path().join("model.fbx");
    fs::copy(fbx_fixtures_dir().join("textured.fbx"), &source).expect("copy fbx");
    let texture_dir = external.path().join("textures");
    fs::create_dir_all(&texture_dir).expect("texture dir");
    fs::copy(
        fbx_fixtures_dir().join("red_diffuse.png"),
        texture_dir.join("wood.png"),
    )
    .expect("copy texture");

    let report = cmd_import_model(project.path(), &source).expect("import fbx");

    let imported = project.path().join("assets/imported/model");
    assert!(imported.join("model.fbx").exists(), "staged fbx");
    assert!(
        imported.join("textures/wood.png").exists(),
        "staged texture preserves its relative path"
    );

    assert_eq!(report.staged_dependencies.len(), 1);
    assert_eq!(report.imported_texture_ids.len(), 1);
    let settings = model_settings(project.path(), "assets/imported/model/model.fbx");
    assert_texture_setting(
        &acacia_fbx::FbxImporter.settings_schema(),
        &settings,
        "textures/wood.png",
        "project://assets/imported/model/textures/wood.png",
    );

    let registry = registry_text(project.path());
    assert!(registry.contains("Mesh"), "a mesh asset was imported");
    assert!(
        registry.contains(".acaciadata"),
        "a material asset was imported"
    );
}

#[test]
fn imports_obj_with_mtl_and_texture() {
    let project = test_project();
    let external = tempfile::tempdir().expect("external tempdir");

    // `cube.obj` -> `cube.mtl` -> `red_diffuse.png`.
    for name in ["cube.obj", "cube.mtl", "red_diffuse.png"] {
        fs::copy(obj_fixtures_dir().join(name), external.path().join(name))
            .unwrap_or_else(|err| panic!("copy {name}: {err}"));
    }

    let report =
        cmd_import_model(project.path(), &external.path().join("cube.obj")).expect("import obj");

    let imported = project.path().join("assets/imported/cube");
    assert!(imported.join("cube.obj").exists(), "staged obj");
    assert!(
        imported.join("cube.mtl").exists(),
        "material library staged next to the obj so mtllib resolves"
    );
    assert!(imported.join("red_diffuse.png").exists(), "staged texture");

    assert_eq!(
        report.imported_texture_ids.len(),
        1,
        "only the image imports"
    );
    let settings = model_settings(project.path(), "assets/imported/cube/cube.obj");
    assert_texture_setting(
        &acacia_obj::ObjImporter.settings_schema(),
        &settings,
        "red_diffuse.png",
        "project://assets/imported/cube/red_diffuse.png",
    );

    let registry = registry_text(project.path());
    assert!(registry.contains("Mesh"), "a mesh asset was imported");
    assert!(
        registry.contains(".acaciadata"),
        "a material asset was imported"
    );
}

#[test]
fn imports_gltf_with_external_buffer_and_image() {
    let project = test_project();
    let (external, gltf) = stage_external_gltf();

    let report = cmd_import_model(project.path(), &gltf).expect("import gltf");

    let imported = project.path().join("assets/imported/scene");
    assert!(imported.join("scene.gltf").exists(), "staged gltf");
    assert!(
        imported.join("geometry.bin").exists(),
        "external buffer staged next to the gltf"
    );
    assert!(
        imported.join("textures/wood.png").exists(),
        "external image staged preserving its relative path"
    );

    assert_eq!(
        report.imported_texture_ids.len(),
        1,
        "only the image imports"
    );
    let settings = model_settings(project.path(), "assets/imported/scene/scene.gltf");
    assert_texture_setting(
        &acacia_gltf::GltfImporter.settings_schema(),
        &settings,
        "textures/wood.png",
        "project://assets/imported/scene/textures/wood.png",
    );

    let registry = registry_text(project.path());
    assert!(registry.contains("Mesh"), "a mesh asset was imported");
    assert!(
        registry.contains(".acaciadata"),
        "a material asset was imported"
    );

    let texture_id = report.imported_texture_ids[0];
    let manifest_text =
        fs::read_to_string(acacia_asset::project_import_manifest_path(project.path()))
            .expect("read import manifest");
    let manifest =
        acacia_asset::ImportManifest::from_toml(&manifest_text).expect("parse import manifest");
    assert!(
        !manifest
            .dependents_of(
                texture_id,
                &acacia_asset::ImportTarget::default().cache_key()
            )
            .is_empty(),
        "a model output must declare the preimported texture as an exact dependency"
    );

    drop(external);
}

#[test]
fn rerun_preserves_non_texture_registry_settings() {
    let project = test_project();
    let external = tempfile::tempdir().expect("external tempdir");
    let glb = external.path().join("BoxVertexColors.glb");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-gltf/tests/fixtures/BoxVertexColors.glb"),
        &glb,
    )
    .expect("copy glb");

    let first = cmd_import_model(project.path(), &glb).expect("first import");
    let registry_path = "assets/imported/BoxVertexColors/BoxVertexColors.glb";
    configure_model_scale(project.path(), &first.staged_path, registry_path, 2.5);

    cmd_import_model(project.path(), &glb).expect("rerun import");
    let settings = model_settings(project.path(), registry_path);
    assert_eq!(
        settings
            .get("scale")
            .and_then(acacia_asset::ImporterSettingValue::as_float),
        Some(2.5)
    );
}

#[test]
fn imports_self_contained_glb() {
    let project = test_project();
    let external = tempfile::tempdir().expect("external tempdir");
    let glb = external.path().join("BoxVertexColors.glb");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-gltf/tests/fixtures/BoxVertexColors.glb"),
        &glb,
    )
    .expect("copy glb");

    let report = cmd_import_model(project.path(), &glb).expect("import glb");

    let imported = project.path().join("assets/imported/BoxVertexColors");
    assert!(imported.join("BoxVertexColors.glb").exists(), "staged glb");
    assert!(
        report.staged_dependencies.is_empty(),
        "a self-contained glb references no external files: {:?}",
        report.staged_dependencies
    );
    let registry = registry_text(project.path());
    assert!(registry.contains("Mesh"), "a mesh asset was imported");
}

#[test]
fn rejects_unsupported_extension() {
    let project = test_project();
    let external = tempfile::tempdir().expect("external tempdir");
    let source = external.path().join("model.png");
    fs::write(&source, b"not a model").expect("write source");

    assert!(cmd_import_model(project.path(), &source).is_err());
}

#[test]
fn production_discovery_rejects_parent_absolute_and_normalized_collisions() {
    let project = tempfile::tempdir().expect("project tempdir");

    let parent_case = tempfile::tempdir().expect("parent case");
    let parent_source = parent_case.path().join("model");
    fs::create_dir_all(&parent_source).expect("parent source dir");
    fs::write(parent_case.path().join("outside.bin"), [0]).expect("outside buffer");
    let parent_gltf = write_buffer_gltf(&parent_source, &["../outside.bin"]);
    assert!(stage_external_model(project.path(), &parent_gltf).is_err());

    let absolute_case = tempfile::tempdir().expect("absolute case");
    let absolute_buffer = absolute_case.path().join("absolute.bin");
    fs::write(&absolute_buffer, [0]).expect("absolute buffer");
    let absolute_reference = absolute_buffer.to_string_lossy().replace('\\', "/");
    let absolute_gltf = write_buffer_gltf(absolute_case.path(), &[&absolute_reference]);
    assert!(stage_external_model(project.path(), &absolute_gltf).is_err());

    let collision_case = tempfile::tempdir().expect("collision case");
    fs::create_dir_all(collision_case.path().join("nested")).expect("nested dir");
    fs::write(collision_case.path().join("nested/data.bin"), [0]).expect("collision buffer");
    let collision_gltf = write_buffer_gltf(
        collision_case.path(),
        &["nested/data.bin", "nested//data.bin"],
    );
    assert!(stage_external_model(project.path(), &collision_gltf).is_err());
}

#[cfg(unix)]
#[test]
fn production_discovery_rejects_source_and_staging_symlink_escapes() {
    use std::os::unix::fs::symlink;

    let project = tempfile::tempdir().expect("project tempdir");
    let source_case = tempfile::tempdir().expect("source case");
    let outside = tempfile::tempdir().expect("outside tempdir");
    fs::write(outside.path().join("outside.bin"), [0]).expect("outside buffer");
    symlink(
        outside.path().join("outside.bin"),
        source_case.path().join("linked.bin"),
    )
    .expect("source symlink");
    let source_gltf = write_buffer_gltf(source_case.path(), &["linked.bin"]);
    assert!(stage_external_model(project.path(), &source_gltf).is_err());

    let ancestor_project = tempfile::tempdir().expect("ancestor project");
    let redirected_assets = tempfile::tempdir().expect("redirected assets");
    symlink(
        redirected_assets.path(),
        ancestor_project.path().join("assets"),
    )
    .expect("assets symlink");
    let self_contained = source_case.path().join("self-contained.glb");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-gltf/tests/fixtures/BoxVertexColors.glb"),
        &self_contained,
    )
    .expect("copy glb");
    assert!(stage_external_model(ancestor_project.path(), &self_contained).is_err());

    let destination_project = tempfile::tempdir().expect("destination project");
    let destination_case = tempfile::tempdir().expect("destination case");
    fs::write(destination_case.path().join("data.bin"), [0]).expect("destination buffer");
    let destination_gltf = write_buffer_gltf(destination_case.path(), &["data.bin"]);
    let staged =
        stage_external_model(destination_project.path(), &destination_gltf).expect("first stage");
    let destination = staged.staged_dependencies[0].staged_path.clone();
    fs::remove_file(&destination).expect("remove staged dependency");
    symlink(outside.path().join("outside.bin"), &destination).expect("destination symlink");
    assert!(stage_external_model(destination_project.path(), &destination_gltf).is_err());
}

fn write_buffer_gltf(directory: &Path, references: &[&str]) -> PathBuf {
    let buffers = references
        .iter()
        .map(|reference| format!(r#"{{"uri":"{reference}","byteLength":1}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let source = directory.join("scene.gltf");
    fs::write(
        &source,
        format!(r#"{{"asset":{{"version":"2.0"}},"buffers":[{buffers}]}}"#),
    )
    .expect("write gltf");
    source
}

/// Write a text `.gltf` whose geometry lives in an external `.bin` and whose
/// base-color texture is an external image, next to those sibling files. Mirrors
/// the acacia-gltf integration fixture. Returns the temp dir (kept alive) and the
/// `.gltf` path.
fn stage_external_gltf() -> (tempfile::TempDir, PathBuf) {
    fn push_f32s(bin: &mut Vec<u8>, values: &[f32]) {
        for value in values {
            bin.extend_from_slice(&value.to_le_bytes());
        }
    }

    let mut bin: Vec<u8> = Vec::new();
    for index in [0u16, 1, 2] {
        bin.extend_from_slice(&index.to_le_bytes());
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let pos_off = bin.len();
    push_f32s(&mut bin, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let uv_off = bin.len();
    push_f32s(&mut bin, &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0]);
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

    let dir = tempfile::tempdir().expect("external tempdir");
    let gltf = dir.path().join("scene.gltf");
    fs::write(&gltf, json).expect("write gltf");
    fs::write(dir.path().join("geometry.bin"), &bin).expect("write buffer");
    let textures = dir.path().join("textures");
    fs::create_dir_all(&textures).expect("texture dir");
    // A real PNG is required because the CLI imports the staged image.
    fs::copy(
        fbx_fixtures_dir().join("red_diffuse.png"),
        textures.join("wood.png"),
    )
    .expect("copy texture");
    (dir, gltf)
}
