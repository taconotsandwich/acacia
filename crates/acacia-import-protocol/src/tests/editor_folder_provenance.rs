use acacia_asset::{
    ImportRole, ImportStage, ImportTarget, ImporterCatalog, ImporterCatalogEntry,
    ImporterDeclaration, ImporterImplementation, ImporterMetadata, ImporterSettingsSchema,
};

use crate::{WorkerInitialization, WorkerReady};

#[test]
fn undeclared_ui_importers_require_editor_target_and_editor_folder_scope() {
    for role in [ImportRole::Editor, ImportRole::Client, ImportRole::Server] {
        for package in ["acacia-ui", "other-package"] {
            for scoped in [false, true] {
                let target = if role == ImportRole::Editor {
                    ImportTarget::editor()
                } else {
                    ImportTarget::standard("linux", role).unwrap()
                };
                let initialization =
                    WorkerInitialization::new("test-engine", target, Vec::new(), Vec::new())
                        .unwrap();
                let mut entry = ImporterCatalogEntry::new(
                    ImporterDeclaration::new(
                        ImporterMetadata::new(
                            "document",
                            "1",
                            package,
                            ["html"],
                            ImportStage::Source,
                        ),
                        ImporterSettingsSchema::empty(),
                    )
                    .unwrap(),
                    ImporterImplementation::BuiltIn,
                    "test-engine",
                )
                .unwrap();
                if scoped {
                    entry = entry
                        .with_editor_only_extensions(vec!["html".to_string()])
                        .unwrap();
                }
                let ready =
                    WorkerReady::new(ImporterCatalog::new(vec![entry]).unwrap(), "worker-build")
                        .unwrap();
                assert_eq!(
                    ready.validate_catalog_provenance(&initialization).is_ok(),
                    role == ImportRole::Editor && package == "acacia-ui" && scoped,
                    "{role:?}, {package}, scoped={scoped}"
                );
            }
        }
    }
}
