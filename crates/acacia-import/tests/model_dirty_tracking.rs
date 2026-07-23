//! Dirty-tracking integration for the model importers.
//!
//! A model import reads more than its source file: the `.mtl` an `.obj` names,
//! its texture images, and the `.objimport`/`.fbximport`/`.gltfimport` sidecar.
//! Each must feed the composite input fingerprint so editing it (or creating a
//! currently-missing sidecar) re-imports. These tests drive the real
//! [`ImportPipeline`] over an on-disk OBJ + MTL and assert the pipeline's own
//! staleness detection fires on those edits, and that the importer logic version
//! participates in the fingerprint.

#![cfg(any(
    feature = "acacia-import-obj",
    all(feature = "acacia-import-gltf", feature = "acacia-animation")
))]

use std::fs;
use std::path::PathBuf;

#[cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
use acacia_asset::{ImportTarget, Importer};
use acacia_core::AssetId;
#[cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
use acacia_import::compute_input_fingerprint;
#[cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
use acacia_import::FbxImporter;
#[cfg(all(
    feature = "acacia-import-gltf",
    any(
        feature = "acacia-animation",
        all(feature = "acacia-import-fbx", feature = "acacia-import-obj")
    )
))]
use acacia_import::GltfImporter;
#[cfg(all(feature = "acacia-import-gltf", feature = "acacia-animation"))]
use acacia_import::ImportOptions;
use acacia_import::ImportPipeline;
#[cfg(feature = "acacia-import-obj")]
use acacia_import::ObjImporter;

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("acacia-model-dirty-{label}-{}", AssetId::new()))
        .join("assets");
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

// A minimal single-triangle OBJ that names its material library, plus a
// texture-free material so the import needs no image decoding.
#[cfg(feature = "acacia-import-obj")]
const CUBE_OBJ: &str = "mtllib tri.mtl\no Tri\nusemtl Mat\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
#[cfg(feature = "acacia-import-obj")]
const CUBE_MTL: &str = "newmtl Mat\nKd 0.8 0.1 0.1\n";

/// Editing the `.mtl` an OBJ reads, and later creating its `.objimport` sidecar,
/// each invalidate the cached import: the pipeline reports the asset stale and a
/// re-import produces a fresh input fingerprint. Without tracking these as input
/// files the edits would be silently ignored.
#[test]
#[cfg(feature = "acacia-import-obj")]
fn obj_mtl_and_sidecar_edits_trigger_reimport() {
    let asset_dir = make_temp_dir("assets");
    let cache_dir = make_temp_dir("cache");
    let obj = asset_dir.join("tri.obj");
    let mtl = asset_dir.join("tri.mtl");
    fs::write(&obj, CUBE_OBJ).expect("write obj");
    fs::write(&mtl, CUBE_MTL).expect("write mtl");

    let mut pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    pipeline
        .register_importer(ObjImporter)
        .expect("register obj importer");

    pipeline.import_all().expect("first import");
    let id = pipeline
        .registry()
        .lookup_by_path("assets/tri.obj")
        .expect("registry entry for tri.obj")
        .id;
    let fp_initial = pipeline
        .manifest()
        .get_for_profile("assets/tri.obj", &pipeline.target().cache_key())
        .expect("manifest entry after first import")
        .input_fingerprint
        .clone();

    assert!(
        pipeline.stale_assets().expect("stale check").is_empty(),
        "nothing should be stale immediately after a fresh import"
    );

    // Edit the external `.mtl`: the model now resolves a different material, so
    // its import must be considered stale even though the `.obj` is untouched.
    fs::write(&mtl, "newmtl Mat\nKd 0.1 0.2 0.9\n").expect("edit mtl");
    assert!(
        pipeline
            .stale_assets()
            .expect("stale after mtl edit")
            .contains(&id),
        "editing the .mtl must mark the model stale"
    );
    pipeline.import_all().expect("reimport after mtl edit");
    let fp_after_mtl = pipeline
        .manifest()
        .get_for_profile("assets/tri.obj", &pipeline.target().cache_key())
        .expect("manifest entry after mtl edit")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_initial, fp_after_mtl,
        "the input fingerprint must change when the .mtl changes"
    );

    // Create the `.objimport` sidecar: it did not exist at first import, so its
    // creation adds a new tracked input and must re-trigger the import.
    fs::write(asset_dir.join("tri.objimport"), "scale = 2.0\n").expect("write sidecar");
    assert!(
        pipeline
            .stale_assets()
            .expect("stale after sidecar create")
            .contains(&id),
        "creating the .objimport sidecar must mark the model stale"
    );
    pipeline
        .import_all()
        .expect("reimport after sidecar create");
    let fp_after_sidecar = pipeline
        .manifest()
        .get_for_profile("assets/tri.obj", &pipeline.target().cache_key())
        .expect("manifest entry after sidecar create")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_after_mtl, fp_after_sidecar,
        "the input fingerprint must change when the sidecar is created"
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

/// V1 importer modes participate in the composite input fingerprint.
#[test]
#[cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
fn importer_v1_fingerprints_participate_in_cache_identity() {
    let expected_v1_fingerprint = if cfg!(feature = "acacia-animation") {
        "v1-animation"
    } else {
        "v1-static"
    };
    assert_eq!(
        FbxImporter::default().metadata().algorithm_version,
        expected_v1_fingerprint,
        "FBX must expose its active V1 asset shape"
    );
    assert_eq!(
        GltfImporter::default().metadata().algorithm_version,
        expected_v1_fingerprint,
        "glTF must expose its active V1 asset shape"
    );
    assert_eq!(
        ObjImporter.metadata().algorithm_version,
        "v1",
        "OBJ must expose its V1 asset shape"
    );

    // Two V1 modes over the same source must not share cached output.
    let dir = make_temp_dir("version");
    let source = dir.join("tri.obj");
    fs::write(&source, CUBE_OBJ).expect("write obj");
    let profile = ImportTarget::default();
    let inputs: Vec<PathBuf> = Vec::new();
    let static_mode = compute_input_fingerprint(&source, &inputs, "v1-static", &profile)
        .expect("static V1 fingerprint");
    let animated_mode = compute_input_fingerprint(&source, &inputs, "v1-animation", &profile)
        .expect("animated V1 fingerprint");
    assert_ne!(
        static_mode, animated_mode,
        "V1 importer modes must have distinct fingerprints"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
#[cfg(all(feature = "acacia-import-gltf", feature = "acacia-animation"))]
fn animation_package_transitions_invalidate_and_replace_model_outputs() {
    let project_dir = make_temp_dir("animation-toggle-project");
    let asset_dir = project_dir.join("assets");
    let cache_dir = project_dir.join(".acacia-cache/test");
    fs::create_dir_all(&asset_dir).expect("create asset directory");
    let source = asset_dir.join("skinned.gltf");
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-gltf/tests/fixtures/SimpleSkinEmbedded.gltf"),
        &source,
    )
    .expect("copy skinned glTF fixture");
    let registry_path = project_dir.join("assets.registry");
    let manifest_path = cache_dir.join("import.manifest");
    let animation_types = [
        "Skeleton",
        "Skin",
        "AnimationClip3D",
        "AnimationGraph",
        "MorphTargetData",
    ];

    let mut static_pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    static_pipeline
        .register_importer(GltfImporter::new(false))
        .expect("register static glTF importer");
    static_pipeline.import_file(&source).expect("static import");
    assert!(static_pipeline
        .registry()
        .all_entries()
        .iter()
        .all(|entry| {
            entry
                .type_name
                .as_deref()
                .is_none_or(|type_name| !animation_types.contains(&type_name))
        }));
    static_pipeline
        .save_state_to_paths(&registry_path, &manifest_path)
        .expect("save static state");

    let mut animated_pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    animated_pipeline
        .register_importer(GltfImporter::new(true))
        .expect("register animated glTF importer");
    animated_pipeline
        .load_state_from_paths(&registry_path, &manifest_path)
        .expect("load static state");
    let animated = animated_pipeline
        .import_file_with_options(&source, ImportOptions::default())
        .expect("animated import");
    assert!(!animated.is_skipped());
    assert!(animated_pipeline
        .registry()
        .all_entries()
        .iter()
        .any(|entry| {
            entry
                .type_name
                .as_deref()
                .is_some_and(|type_name| animation_types.contains(&type_name))
        }));
    animated_pipeline
        .save_state_to_paths(&registry_path, &manifest_path)
        .expect("save animated state");

    let mut static_again = ImportPipeline::new(&asset_dir, &cache_dir);
    static_again
        .register_importer(GltfImporter::new(false))
        .expect("register static glTF importer");
    static_again
        .load_state_from_paths(&registry_path, &manifest_path)
        .expect("load animated state");
    let static_outcome = static_again
        .import_file_with_options(&source, ImportOptions::default())
        .expect("static reimport");
    assert!(!static_outcome.is_skipped());
    assert!(static_again.registry().all_entries().iter().all(|entry| {
        entry
            .type_name
            .as_deref()
            .is_none_or(|type_name| !animation_types.contains(&type_name))
    }));

    drop(static_again);
    fs::remove_dir_all(&project_dir).ok();
}
