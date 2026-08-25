//! Dirty-tracking integration for the model importers.
//!
//! A model import reads more than its source file: the `.mtl` an `.obj` names,
//! its texture images, and glTF buffers. Each must be declared in the action
//! identity so editing it re-imports. These tests drive the real
//! [`ProjectImportService`] over an on-disk OBJ + MTL and assert the service's
//! staleness detection fires on external dependency edits, and that the
//! importer logic version participates in the action.

#![cfg(any(
    feature = "acacia-import-obj",
    all(feature = "acacia-import-gltf", feature = "acacia-animation3d")
))]
#![cfg(feature = "import-worker-fixtures")]

use std::fs;
use std::path::PathBuf;

use acacia_core::AssetId;
#[cfg(all(feature = "acacia-import-gltf", feature = "acacia-animation3d"))]
use acacia_import::ImportOptions;
use acacia_import::ProjectImportService;

mod support;

fn make_temp_project(label: &str) -> PathBuf {
    let project_root =
        std::env::temp_dir().join(format!("acacia-model-dirty-{label}-{}", AssetId::new()));
    fs::create_dir_all(project_root.join("assets")).expect("create temp project");
    project_root.canonicalize().expect("canonical temp project")
}

fn service_with_packages(
    project_root: &std::path::Path,
    engine_packages: &[&str],
) -> ProjectImportService {
    support::import_service(
        project_root,
        acacia_asset::ImportTarget::default(),
        engine_packages,
    )
}

// A minimal single-triangle OBJ that names its material library, plus a
// texture-free material so the import needs no image decoding.
#[cfg(feature = "acacia-import-obj")]
const CUBE_OBJ: &str = "mtllib tri.mtl\no Tri\nusemtl Mat\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
#[cfg(feature = "acacia-import-obj")]
const CUBE_MTL: &str = "newmtl Mat\nKd 0.8 0.1 0.1\n";

/// Editing the `.mtl` an OBJ reads invalidates the stored import: the service
/// reports the asset stale and a re-import produces a different action.
#[test]
#[cfg(feature = "acacia-import-obj")]
fn obj_mtl_edits_trigger_reimport() {
    let project_root = make_temp_project("obj");
    let asset_dir = project_root.join("assets");
    let obj = asset_dir.join("tri.obj");
    let mtl = asset_dir.join("tri.mtl");
    fs::write(&obj, CUBE_OBJ).expect("write obj");
    fs::write(&mtl, CUBE_MTL).expect("write mtl");

    let service = service_with_packages(&project_root, &["acacia-import-obj"]);

    service.import_all().expect("first import");
    let transaction = service.begin().expect("inspect first import");
    let id = transaction
        .registry()
        .lookup_by_path("assets/tri.obj")
        .expect("registry entry for tri.obj")
        .id();
    let source_key = acacia_asset::AssetKey::project("tri.obj").unwrap();
    let action_initial = transaction
        .manifest()
        .get(&source_key)
        .expect("manifest entry after first import")
        .action
        .clone();
    drop(transaction);

    assert!(
        service.stale_assets().expect("stale check").is_empty(),
        "nothing should be stale immediately after a fresh import"
    );

    // Edit the external `.mtl`: the model now resolves a different material, so
    // its import must be considered stale even though the `.obj` is untouched.
    fs::write(&mtl, "newmtl Mat\nKd 0.1 0.2 0.9\n").expect("edit mtl");
    assert!(
        service
            .stale_assets()
            .expect("stale after mtl edit")
            .contains(&id),
        "editing the .mtl must mark the model stale"
    );
    service.import_all().expect("reimport after mtl edit");
    let action_after_mtl = service
        .begin()
        .expect("inspect reimport")
        .manifest()
        .get(&source_key)
        .expect("manifest entry after mtl edit")
        .action
        .clone();
    assert_ne!(
        action_initial, action_after_mtl,
        "the complete action must change when the .mtl changes"
    );

    fs::remove_dir_all(&project_root).ok();
}

/// Importer modes participate in the complete action identity.
#[test]
#[cfg(all(
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-import-obj"
))]
fn importer_modes_participate_in_import_identity() {
    let static_project = tempfile::tempdir().unwrap();
    let static_service = support::import_service(
        static_project.path(),
        acacia_asset::ImportTarget::default(),
        &[
            "acacia-import-fbx",
            "acacia-import-gltf",
            "acacia-import-obj",
        ],
    );
    assert_eq!(
        catalog_entry(&static_service, "fbx")
            .unwrap()
            .metadata()
            .algorithm_version,
        acacia_fbx::FBX_IMPORTER_STATIC_ALGORITHM,
        "FBX must expose its active typed-payload asset shape"
    );
    assert_eq!(
        catalog_entry(&static_service, "gltf")
            .unwrap()
            .metadata()
            .algorithm_version,
        acacia_gltf::GLTF_IMPORTER_STATIC_ALGORITHM,
        "glTF must expose its active typed-payload asset shape"
    );
    assert_eq!(
        catalog_entry(&static_service, "obj")
            .unwrap()
            .metadata()
            .algorithm_version,
        acacia_obj::OBJ_IMPORTER_ALGORITHM,
        "OBJ must expose its typed-payload asset shape"
    );

    let static_mode = catalog_entry(&static_service, "gltf")
        .unwrap()
        .metadata()
        .algorithm_version
        .clone();
    let animated_project = tempfile::tempdir().unwrap();
    let animated_service = support::import_service(
        animated_project.path(),
        acacia_asset::ImportTarget::default(),
        &[
            "acacia-animation3d",
            "acacia-import-fbx",
            "acacia-import-gltf",
            "acacia-import-obj",
        ],
    );
    let animated_mode = catalog_entry(&animated_service, "gltf")
        .unwrap()
        .metadata()
        .algorithm_version
        .clone();
    assert_eq!(animated_mode, acacia_gltf::GLTF_IMPORTER_ANIMATED_ALGORITHM);
    assert_ne!(
        static_mode, animated_mode,
        "importer modes must have distinct action provenance"
    );
}

#[test]
#[cfg(all(feature = "acacia-import-gltf", feature = "acacia-animation3d"))]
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
        "acacia.animation3d.skeleton",
        "acacia.animation3d.skin",
        "acacia.animation3d.animationclip3d",
        "acacia.animation3d.animationgraph",
        "acacia.animation3d.morphtargetdata",
    ];

    let static_service = service_with_packages(&project_root, &["acacia-import-gltf"]);
    static_service.import_file(&source).expect("static import");
    assert!(static_service
        .begin()
        .unwrap()
        .registry()
        .all_entries()
        .iter()
        .all(|entry| !animation_types.contains(&entry.type_name())));

    let animated_service =
        service_with_packages(&project_root, &["acacia-animation3d", "acacia-import-gltf"]);
    let animated = animated_service
        .import_file_with_options(&source, ImportOptions::default())
        .expect("animated import");
    assert!(!animated.is_skipped());
    assert!(animated_service
        .begin()
        .unwrap()
        .registry()
        .all_entries()
        .iter()
        .all(|entry| !animation_types.contains(&entry.type_name())));

    let static_again = service_with_packages(&project_root, &["acacia-import-gltf"]);
    let static_outcome = static_again
        .import_file_with_options(&source, ImportOptions::default())
        .expect("static reimport");
    assert!(!static_outcome.is_skipped());
    assert!(static_again
        .begin()
        .unwrap()
        .registry()
        .all_entries()
        .iter()
        .all(|entry| { !animation_types.contains(&entry.type_name()) }));

    drop(static_again);
    fs::remove_dir_all(&project_root).ok();
}

fn catalog_entry(
    service: &ProjectImportService,
    importer_id: &str,
) -> Option<acacia_asset::ImporterCatalogEntry> {
    service
        .catalog_snapshot()
        .expect("catalog snapshot")
        .importers()
        .iter()
        .find(|entry| entry.metadata().id == importer_id)
        .cloned()
}
