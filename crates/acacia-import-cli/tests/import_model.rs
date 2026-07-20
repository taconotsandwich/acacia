//! End-to-end coverage for the `import-model` subcommand across every model
//! format it accepts. Each test stages a source (plus everything it references)
//! from a temporary "external" directory into a temporary project, asserts the
//! staged file set lands under `assets/imported/`, that the settings sidecar is
//! staged/rewritten, and that the import pipeline then imports the staged source
//! into mesh/material assets.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_import_cli::cmd_import_model;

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

#[test]
fn imports_fbx_with_external_texture() {
    let project = test_project();
    let external = tempfile::tempdir().expect("external tempdir");

    // `textured.fbx` references `textures/wood.png`; stage that sibling image so
    // the reference resolves.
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

    // The sidecar was created with the texture remap pointing the model's
    // original reference at the staged copy.
    let sidecar = fs::read_to_string(imported.join("model.fbximport")).expect("staged sidecar");
    assert!(
        sidecar.contains(
            "\"textures/wood.png\" = \"project://assets/imported/model/textures/wood.png\""
        ),
        "sidecar remaps the texture: {sidecar}"
    );

    assert_eq!(report.staged_sidecars.len(), 1);
    assert_eq!(report.imported_sidecar_ids.len(), 1);
    assert!(report.missing_sidecars.is_empty());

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

    // The `.mtl` is copied verbatim (not treated as a texture), and only the
    // image is remapped in the created sidecar.
    let sidecar = fs::read_to_string(imported.join("cube.objimport")).expect("staged sidecar");
    assert!(
        sidecar
            .contains("\"red_diffuse.png\" = \"project://assets/imported/cube/red_diffuse.png\""),
        "sidecar remaps the texture: {sidecar}"
    );
    assert_eq!(
        report.imported_sidecar_ids.len(),
        1,
        "only the image imports"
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

    // The `.bin` buffer is copied verbatim (not a texture); only the image is
    // remapped in the created `.gltfimport` sidecar.
    let sidecar = fs::read_to_string(imported.join("scene.gltfimport")).expect("staged sidecar");
    assert!(
        sidecar.contains(
            "\"textures/wood.png\" = \"project://assets/imported/scene/textures/wood.png\""
        ),
        "sidecar remaps the texture: {sidecar}"
    );
    assert_eq!(
        report.imported_sidecar_ids.len(),
        1,
        "only the image imports"
    );

    let registry = registry_text(project.path());
    assert!(registry.contains("Mesh"), "a mesh asset was imported");
    assert!(
        registry.contains(".acaciadata"),
        "a material asset was imported"
    );

    drop(external);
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
        report.staged_sidecars.is_empty(),
        "a self-contained glb references no external files: {:?}",
        report.staged_sidecars
    );
    assert!(report.missing_sidecars.is_empty());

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
    // A real PNG is required: the CLI pre-imports the staged image through the
    // image pipeline, which decodes it.
    fs::copy(
        fbx_fixtures_dir().join("red_diffuse.png"),
        textures.join("wood.png"),
    )
    .expect("copy texture");
    (dir, gltf)
}
