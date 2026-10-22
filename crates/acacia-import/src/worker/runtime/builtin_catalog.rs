use acacia_asset::{ImportRole, ImporterCatalog};
use acacia_import_protocol::WorkerInitialization;

pub(super) fn required_engine_packages(initialization: &WorkerInitialization) -> Vec<String> {
    let mut packages = initialization.engine_packages().to_vec();
    if initialization.target().role() == ImportRole::Editor {
        if let Err(index) = packages.binary_search_by(|package| package.as_str().cmp("acacia-ui")) {
            packages.insert(index, "acacia-ui".to_string());
        }
    }
    packages
}

pub(super) fn scope_editor_ui_importers(
    catalog: ImporterCatalog,
    initialization: &WorkerInitialization,
) -> ImporterCatalog {
    if initialization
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
            } else if entry.metadata().id == "copy"
                && entry
                    .metadata()
                    .extensions
                    .iter()
                    .any(|extension| extension == "css")
            {
                entry
                    .with_editor_only_extensions(vec!["css".to_string()])
                    .expect("the copy importer declares its stylesheet extension")
            } else {
                entry
            }
        })
        .collect();
    ImporterCatalog::new(entries).expect("restricting source scopes preserves catalog ownership")
}

#[cfg(test)]
#[path = "../../tests/worker/runtime/builtin_catalog/mod.rs"]
mod tests;
