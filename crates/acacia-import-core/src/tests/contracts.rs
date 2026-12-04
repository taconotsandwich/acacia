use std::sync::Arc;

use acacia_asset::{AssetRegistryError, Importer, ImporterSettings};
use acacia_core::AssetId;

use crate::copy_importer::{CopyImporter, CopyImporterExtension, CopyImporterExtensions};
use crate::source::AcaciaDataSource;
use crate::typed_data::{TypedDataImporter, TypedDataImporters, UnavailableTypedData, resolved_reference};

#[test]
fn excluded_builtins_can_be_replaced_by_package_extensions() {
    let mut extensions = CopyImporterExtensions::default();
    extensions.exclude_builtin("txt");
    extensions.exclude_builtin("json");
    extensions.exclude_builtin("txt");
    extensions.register(CopyImporterExtension::new("txt", "fixture.text", |_| Ok(())));
    assert_eq!(
        CopyImporter::new(extensions).metadata().extensions,
        ["toml", "yaml", "cur", "eot", "woff", "woff2", "svg", "txt"]
    );
}

#[test]
fn parsed_source_keeps_its_original_path_and_text() {
    let path = "assets/authored/example.acaciadata";
    let text = "# authored comment\ntype = 'Example'\nvalue = 42\n";
    let source = AcaciaDataSource::parse(path, text).unwrap();
    assert_eq!(source.path(), path);
    assert_eq!(source.text(), text);
    assert_eq!(source.type_name().unwrap(), "Example");
}

#[test]
fn typed_registry_replaces_only_the_named_importer() {
    let importer = |package| -> Arc<dyn TypedDataImporter> {
        Arc::new(UnavailableTypedData {
            type_name: "Fixture",
            package,
        })
    };
    let original = importer("fixture.original");
    let replacement = importer("fixture.replacement");
    let mut registry = TypedDataImporters::default();
    assert!(registry.get("Fixture").is_none());
    registry.insert(Arc::clone(&original));
    assert!(Arc::ptr_eq(registry.get("Fixture").unwrap(), &original));
    registry.insert(Arc::clone(&replacement));
    assert!(Arc::ptr_eq(registry.get("Fixture").unwrap(), &replacement));
    assert!(registry.get("Unregistered").is_none());
}

#[test]
fn unresolved_execution_reference_reports_the_authored_field() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.acaciadata");
    std::fs::write(&source, "type = 'Example'\n").unwrap();
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        directory.path().join("cache").to_string_lossy(),
        ImporterSettings::empty(),
    );
    let error = resolved_reference(&request, "frames[2].sprite", "assets/missing.png").unwrap_err();
    let AssetRegistryError::ImportField { field, message } = error else {
        panic!("an unresolved reference must identify its authored field");
    };
    assert_eq!(field, "frames[2].sprite");
    assert_eq!(message, "'assets/missing.png' was not resolved during analysis");
}

#[cfg(feature = "model-textures")]
mod model {
    use std::path::{Path, PathBuf};

    use acacia_asset::{ImportExecuteRequest, ImportResult, ImportValidateSettingsRequest, ImporterSettingValue};
    use acacia_model_import::{ModelImportCapabilities, TextureEncoder};

    use super::{AssetRegistryError, Importer, ImporterSettings};
    use crate::model_importer::{AtexModelImporter, ModelFormatImporter};

    #[derive(Clone, Copy)]
    struct Format;

    impl ModelFormatImporter for Format {
        fn id(&self) -> &'static str {
            "fixture"
        }

        fn algorithm_version(&self) -> &'static str {
            "fixture-algorithm"
        }

        fn package(&self) -> &'static str {
            "acacia-core"
        }

        fn extensions(&self) -> &'static [&'static str] {
            &["fixture"]
        }

        fn capabilities(&self) -> ModelImportCapabilities {
            ModelImportCapabilities::obj(false)
        }

        fn input_files(&self, _: &Path, _: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
            panic!("settings validation must not discover source inputs")
        }

        fn import_with_encoder(
            &self,
            _: &ImportExecuteRequest,
            _: &dyn TextureEncoder,
        ) -> Result<ImportResult, AssetRegistryError> {
            panic!("settings validation must not import a model")
        }
    }

    #[test]
    fn adapter_validates_model_settings_before_import() {
        let importer = AtexModelImporter::new(Format);
        let defaults = importer.settings_schema().defaults();
        importer
            .validate_settings(&ImportValidateSettingsRequest {
                settings: defaults.clone(),
            })
            .unwrap();
        let mut values = defaults.values().clone();
        values.insert("scale".to_owned(), ImporterSettingValue::Float(0.0));
        let error = importer
            .validate_settings(&ImportValidateSettingsRequest {
                settings: ImporterSettings::new(values).unwrap(),
            })
            .unwrap_err();
        assert!(error.to_string().contains("scale"), "{error}");
    }
}
