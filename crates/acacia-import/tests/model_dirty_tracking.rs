//! Dirty-tracking integration for the model importers.
//!
//! A model import reads more than its source file: the `.mtl` an `.obj` names,
//! its texture images, and glTF buffers. Each must feed the composite input
//! fingerprint so editing it re-imports. These tests drive the real
//! [`ImportPipeline`] over an on-disk OBJ + MTL and assert the pipeline's own
//! staleness detection fires on external dependency edits, and that the
//! importer logic version participates in the fingerprint.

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
use acacia_asset::ImportTarget;
use acacia_asset::Importer;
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
#[cfg(feature = "acacia-import-obj")]
use acacia_import::ObjImporter;
use acacia_import::{ImportPipeline, ImporterRegistry};

fn make_temp_project(label: &str) -> PathBuf {
    let project_root =
        std::env::temp_dir().join(format!("acacia-model-dirty-{label}-{}", AssetId::new()));
    fs::create_dir_all(project_root.join("assets")).expect("create temp project");
    project_root
}

fn pipeline_with_importer(
    project_root: impl Into<PathBuf>,
    importer: impl Importer,
) -> ImportPipeline {
    let mut registry = ImporterRegistry::new();
    registry
        .register(importer)
        .expect("register model importer");
    registry.into_pipeline(project_root)
}

// A minimal single-triangle OBJ that names its material library, plus a
// texture-free material so the import needs no image decoding.
#[cfg(feature = "acacia-import-obj")]
const CUBE_OBJ: &str = "mtllib tri.mtl\no Tri\nusemtl Mat\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
#[cfg(feature = "acacia-import-obj")]
const CUBE_MTL: &str = "newmtl Mat\nKd 0.8 0.1 0.1\n";

/// Editing the `.mtl` an OBJ reads invalidates the stored import: the pipeline
/// reports the asset stale and a re-import produces a fresh input fingerprint.
#[test]
#[cfg(feature = "acacia-import-obj")]
fn obj_mtl_edits_trigger_reimport() {
    let project_root = make_temp_project("obj");
    let asset_dir = project_root.join("assets");
    let obj = asset_dir.join("tri.obj");
    let mtl = asset_dir.join("tri.mtl");
    fs::write(&obj, CUBE_OBJ).expect("write obj");
    fs::write(&mtl, CUBE_MTL).expect("write mtl");

    let mut pipeline = pipeline_with_importer(&project_root, ObjImporter);

    pipeline.import_all().expect("first import");
    let id = pipeline
        .registry()
        .lookup_by_path("assets/tri.obj")
        .expect("registry entry for tri.obj")
        .id();
    let fp_initial = pipeline
        .manifest()
        .get("assets/tri.obj")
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
        .get("assets/tri.obj")
        .expect("manifest entry after mtl edit")
        .input_fingerprint
        .clone();
    assert_ne!(
        fp_initial, fp_after_mtl,
        "the input fingerprint must change when the .mtl changes"
    );

    fs::remove_dir_all(&project_root).ok();
}

/// V1 importer modes participate in the composite input fingerprint.
#[test]
#[cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
fn importer_v1_fingerprints_participate_in_import_identity() {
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

    // Two V1 modes over the same source must not share an import result.
    let project_root = make_temp_project("version");
    let source = project_root.join("assets/tri.obj");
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

    fs::remove_dir_all(&project_root).ok();
}

#[test]
#[cfg(all(feature = "acacia-import-gltf", feature = "acacia-animation"))]
fn animation_package_transitions_invalidate_without_rewriting_model_settings() {
    let project_root = make_temp_project("animation-toggle");
    let asset_dir = project_root.join("assets");
    let source = asset_dir.join("skinned.gltf");
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-gltf/tests/fixtures/SimpleSkinEmbedded.gltf"),
        &source,
    )
    .expect("copy skinned glTF fixture");
    let animation_types = [
        "Skeleton",
        "Skin",
        "AnimationClip3D",
        "AnimationGraph",
        "MorphTargetData",
    ];

    let mut static_pipeline = pipeline_with_importer(&project_root, GltfImporter::new(false));
    static_pipeline.import_file(&source).expect("static import");
    assert!(static_pipeline
        .registry()
        .all_entries()
        .iter()
        .all(|entry| !animation_types.contains(&entry.type_name())));
    static_pipeline.save_state().expect("save static state");

    let mut animated_pipeline = pipeline_with_importer(&project_root, GltfImporter::new(true));
    animated_pipeline.load_state().expect("load static state");
    let animated = animated_pipeline
        .import_file_with_options(&source, ImportOptions::default())
        .expect("animated import");
    assert!(!animated.is_skipped());
    assert!(animated_pipeline
        .registry()
        .all_entries()
        .iter()
        .all(|entry| !animation_types.contains(&entry.type_name())));
    animated_pipeline.save_state().expect("save animated state");

    let mut static_again = pipeline_with_importer(&project_root, GltfImporter::new(false));
    static_again.load_state().expect("load animated state");
    let static_outcome = static_again
        .import_file_with_options(&source, ImportOptions::default())
        .expect("static reimport");
    assert!(!static_outcome.is_skipped());
    assert!(static_again
        .registry()
        .all_entries()
        .iter()
        .all(|entry| { !animation_types.contains(&entry.type_name()) }));

    drop(static_again);
    fs::remove_dir_all(&project_root).ok();
}
