use acacia_asset::{ImportRole, ImporterCatalog};
use acacia_import_protocol::WorkerInitialization;

pub(super) fn scope_editor_ui_importers(
    catalog: ImporterCatalog,
    initialization: &WorkerInitialization,
) -> ImporterCatalog {
    if initialization.target().role() != ImportRole::Editor
        || initialization
            .engine_packages()
            .iter()
            .any(|package| package == "acacia-ui")
    {
        return catalog;
    }
    let entries = catalog
        .into_importers()
        .into_iter()
        .map(|entry| {
            if entry.metadata().package == "acacia-ui" {
                let extensions = entry.metadata().extensions.clone();
                entry
                    .with_editor_only_extensions(extensions)
                    .expect("restricting a built-in importer's declared extensions is valid")
            } else {
                entry
            }
        })
        .collect();
    ImporterCatalog::new(entries).expect("restricting source scopes preserves catalog ownership")
}
