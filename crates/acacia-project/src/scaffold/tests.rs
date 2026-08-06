fn open_project_import_store(project: &std::path::Path) -> acacia_asset::ProjectImportStore {
    let store =
        acacia_asset::ProjectImportStore::open(project).expect("project import store must open");
    assert!(
        store.generation_sha256().is_some(),
        "scaffold must copy an active import generation"
    );
    store
}

fn project_registry_toml(project: &std::path::Path) -> String {
    open_project_import_store(project)
        .registry()
        .to_toml()
        .expect("active registry must serialize")
}

include!("tests/project_files.rs");
include!("tests/templates.rs");
include!("tests/package_and_helpers.rs");
include!("tests/rust_template.rs");
