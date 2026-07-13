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
use acacia_asset::{Importer, PlatformProfile};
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
    let dir = std::env::temp_dir().join(format!("acacia-model-dirty-{label}-{}", AssetId::new()));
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
    pipeline.register_importer(ObjImporter);

    pipeline.import_all().expect("first import");
    let id = pipeline
        .registry()
        .lookup_by_path("tri.obj")
        .expect("registry entry for tri.obj")
        .id;
    let fp_initial = pipeline
        .manifest()
        .get(id)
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
        .get(id)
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
        .get(id)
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

/// The model importers carry the bumped logic versions, and the version string
/// participates in the composite input fingerprint (so a future bump invalidates
/// every cached artifact for that importer).
#[test]
#[cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
fn importer_versions_are_bumped_and_participate_in_fingerprint() {
    let expected_model_version = if cfg!(feature = "acacia-animation") {
        "7-animation"
    } else {
        "7-static"
    };
    assert_eq!(
        FbxImporter::default().version(),
        expected_model_version,
        "FBX version bumped for combined-specular source handling"
    );
    assert_eq!(
        GltfImporter::default().version(),
        expected_model_version,
        "glTF version bumped for shared UV and combined-specular handling"
    );
    assert_eq!(
        ObjImporter.version(),
        "4",
        "OBJ version bumped with the shared combined-specular frontend"
    );

    // Two fingerprints over the same source differ only by importer version,
    // proving a version bump alone invalidates the cache.
    let dir = make_temp_dir("version");
    let source = dir.join("tri.obj");
    fs::write(&source, CUBE_OBJ).expect("write obj");
    let profile = PlatformProfile::default();
    let inputs: Vec<PathBuf> = Vec::new();
    let fp_v1 = compute_input_fingerprint(&source, &inputs, "1", &profile).expect("fp v1");
    let fp_v2 = compute_input_fingerprint(&source, &inputs, "2", &profile).expect("fp v2");
    assert_ne!(fp_v1, fp_v2, "importer version must change the fingerprint");

    fs::remove_dir_all(&dir).ok();
}

#[test]
#[cfg(all(feature = "acacia-import-gltf", feature = "acacia-animation"))]
fn animation_package_transitions_invalidate_and_replace_model_outputs() {
    let asset_dir = make_temp_dir("animation-toggle-assets");
    let cache_dir = make_temp_dir("animation-toggle-cache");
    let source = asset_dir.join("skinned.gltf");
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-gltf/tests/fixtures/SimpleSkinEmbedded.gltf"),
        &source,
    )
    .expect("copy skinned glTF fixture");
    let registry_path = cache_dir.join("assets.registry");
    let manifest_path = cache_dir.join("import.manifest");
    let animation_types = [
        "Skeleton",
        "Skin",
        "AnimationClip3D",
        "AnimationGraph",
        "MorphTargetData",
    ];

    let mut static_pipeline = ImportPipeline::new(&asset_dir, &cache_dir);
    static_pipeline.register_importer(GltfImporter::new(false));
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
    animated_pipeline.register_importer(GltfImporter::new(true));
    animated_pipeline
        .load_state_from_paths(&registry_path, &manifest_path)
        .expect("load static state");
    let animated = animated_pipeline
        .import_file_with_options(&source, ImportOptions::default())
        .expect("animated import");
    assert!(!animated.skipped);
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
    static_again.register_importer(GltfImporter::new(false));
    static_again
        .load_state_from_paths(&registry_path, &manifest_path)
        .expect("load animated state");
    let static_outcome = static_again
        .import_file_with_options(&source, ImportOptions::default())
        .expect("static reimport");
    assert!(!static_outcome.skipped);
    assert!(static_again.registry().all_entries().iter().all(|entry| {
        entry
            .type_name
            .as_deref()
            .is_none_or(|type_name| !animation_types.contains(&type_name))
    }));

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
