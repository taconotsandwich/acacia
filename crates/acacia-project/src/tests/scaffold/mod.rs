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

include!("project_files.rs");
include!("build_props.rs");
include!("templates.rs");
include!("package_and_helpers.rs");
include!("rust_template.rs");
