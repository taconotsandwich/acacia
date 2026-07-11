//! Dirty-tracking integration for the model importers.
//!
//! A model import reads more than its source file: the `.mtl` an `.obj` names,
//! its texture images, and the `.objimport`/`.fbximport`/`.gltfimport` sidecar.
//! Each must feed the composite input fingerprint so editing it (or creating a
//! currently-missing sidecar) re-imports. These tests drive the real
//! [`ImportPipeline`] over an on-disk OBJ + MTL and assert the pipeline's own
//! staleness detection fires on those edits, and that the importer logic version
//! participates in the fingerprint.

#![cfg(all(feature = "acacia-render3d", feature = "acacia-animation"))]

use std::fs;
use std::path::PathBuf;

use acacia_asset::{Importer, PlatformProfile};
use acacia_core::AssetId;
use acacia_import::{
    compute_input_fingerprint, FbxImporter, GltfImporter, ImportPipeline, ObjImporter,
};

fn make_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("acacia-model-dirty-{label}-{}", AssetId::new()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

// A minimal single-triangle OBJ that names its material library, plus a
// texture-free material so the import needs no image decoding.
const CUBE_OBJ: &str = "mtllib tri.mtl\no Tri\nusemtl Mat\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
const CUBE_MTL: &str = "newmtl Mat\nKd 0.8 0.1 0.1\n";

/// Editing the `.mtl` an OBJ reads, and later creating its `.objimport` sidecar,
/// each invalidate the cached import: the pipeline reports the asset stale and a
/// re-import produces a fresh input fingerprint. Without tracking these as input
/// files the edits would be silently ignored.
#[test]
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
fn importer_versions_are_bumped_and_participate_in_fingerprint() {
    assert_eq!(
        FbxImporter.version(),
        "6",
        "FBX version bumped for combined-specular source handling"
    );
    assert_eq!(
        GltfImporter.version(),
        "6",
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
