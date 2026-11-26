//! The Aseprite importer's settings as the editor registers, renders and
//! edits them for a project that enables the package.

use std::path::{Path, PathBuf};

use acacia_asset::{ImporterSettings, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_editor::project::{
    create_project_into_state, register_project_asset, set_project_asset_field_journaled,
};
use acacia_editor::state::{EditorState, InspectorField};
use acacia_import::ProjectImportService;

fn enable_engine_package(project_dir: &Path, package: &str) {
    let manifest_path = project_dir.join("acacia.toml");
    let mut manifest =
        toml::from_str::<toml::Value>(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    if !enabled.iter().any(|value| value.as_str() == Some(package)) {
        enabled.push(toml::Value::String(package.to_owned()));
    }
    std::fs::write(manifest_path, toml::to_string(&manifest).unwrap()).unwrap();
}

fn project_with_aseprite_source(
    bytes: &[u8],
) -> (
    tempfile::TempDir,
    EditorState,
    ProjectImportService,
    String,
    PathBuf,
) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    enable_engine_package(&project_dir, "acacia-import-aseprite");
    service.reload_importers().unwrap();
    let source_file = project_dir.join("assets/sprites/hero.aseprite");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();
    std::fs::write(&source_file, bytes).unwrap();
    register_project_asset(&service, &mut state, "assets/sprites/hero.aseprite").unwrap();
    let asset_id = state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/sprites/hero.aseprite")
        .expect("registered Aseprite source")
        .id
        .clone();
    (temp, state, service, asset_id, source_file)
}

fn importer_setting_rows(state: &EditorState, asset_id: &str) -> Vec<InspectorField> {
    state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.id == asset_id)
        .expect("asset is present")
        .inspector_fields
        .iter()
        .filter(|field| field.group == "Import" && field.editable)
        .cloned()
        .collect()
}

fn import_generation_count(project_dir: &Path) -> usize {
    std::fs::read_dir(project_dir.join("caches/imports/generations"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|file_type| file_type.is_dir()))
        .count()
}

fn current_import_generation(project_dir: &Path) -> Sha256Digest {
    ProjectImportStore::open(project_dir)
        .unwrap()
        .generation_sha256()
        .expect("project has a committed import generation")
        .clone()
}

fn current_importer_settings(project_dir: &Path, asset_id: &str) -> ImporterSettings {
    let store = ProjectImportStore::open(project_dir).unwrap();
    store
        .registry()
        .lookup(asset_id.parse::<AssetId>().unwrap())
        .expect("asset is registered")
        .importer()
        .expect("asset has an importer binding")
        .settings()
        .clone()
}

#[test]
fn aseprite_registration_persists_catalog_default_settings() {
    let (temp, _state, service, asset_id, source_file) =
        project_with_aseprite_source(b"invalid-aseprite");
    let project_dir = temp.path().join("sample-project");
    let registry = ProjectImportStore::open(&project_dir)
        .unwrap()
        .registry()
        .clone();
    let entry = registry
        .lookup(asset_id.parse::<AssetId>().unwrap())
        .unwrap();
    let importers = service.catalog_snapshot().unwrap();
    let expected = importers.default_binding_for_source(&source_file).unwrap();
    assert_eq!(entry.importer(), Some(&expected));
}

#[test]
fn aseprite_catalog_renders_all_authoritative_settings() {
    let (_temp, state, _service, asset_id, _source_file) =
        project_with_aseprite_source(b"invalid-aseprite");
    let rows = importer_setting_rows(&state, &asset_id);

    assert_eq!(
        rows.iter()
            .map(|field| field.field_key.as_str())
            .collect::<Vec<_>>(),
        [
            "/atlas_padding",
            "/color_space",
            "/filter",
            "/generate_mips",
            "/pixels_per_unit",
            "/premultiply",
            "/wrap",
        ]
    );
    assert_eq!(
        rows.iter()
            .find(|field| field.field_key == "/atlas_padding")
            .unwrap()
            .value,
        "1"
    );
}

#[test]
fn failed_aseprite_setting_import_keeps_exact_base_generation() {
    let (temp, mut state, service, asset_id, _source_file) =
        project_with_aseprite_source(b"invalid-aseprite");
    let project_dir = temp.path().join("sample-project");
    let before_generation = current_import_generation(&project_dir);
    let before_generation_count = import_generation_count(&project_dir);
    let before_settings = current_importer_settings(&project_dir, &asset_id);

    assert!(
        set_project_asset_field_journaled(&service, &mut state, &asset_id, "/atlas_padding", "4",)
            .is_err()
    );
    assert_eq!(current_import_generation(&project_dir), before_generation);
    assert_eq!(
        current_importer_settings(&project_dir, &asset_id),
        before_settings
    );
    assert_eq!(
        import_generation_count(&project_dir),
        before_generation_count
    );
}
