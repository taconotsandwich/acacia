use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterImplementation, ImporterMetadata,
};
use acacia_import::{ImporterCatalogError, ImporterRegistry, ImporterResolutionError};

struct NewFormatImporter;

impl Importer for NewFormatImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test.new-format",
            "1",
            "acacia-core",
            ["newfmt"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source = std::fs::read(&ctx.source_path())?;
        let output_path = PathBuf::from(ctx.output_path(ctx.asset_id())).with_extension("newdata");
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&output_path, source)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "NewAsset",
            output_path.to_string_lossy(),
            Vec::new(),
        ))
    }
}

struct CollidingImporter;

impl Importer for CollidingImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test.collision",
            "1",
            "acacia-core",
            ["NEWFMT"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(&self, _ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        unreachable!("a colliding importer must never enter the catalog")
    }
}

#[test]
fn public_catalog_is_case_normalized_strict_and_atomic() {
    let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
    registry
        .register(NewFormatImporter, ImporterImplementation::BuiltIn)
        .unwrap();

    assert_eq!(
        registry
            .resolve(Path::new("assets/example.NEWFMT"))
            .unwrap()
            .metadata()
            .id,
        "test.new-format"
    );
    assert!(matches!(
        registry.resolve(Path::new("assets/example.unknown")),
        Err(ImporterResolutionError::UnknownExtension { .. })
    ));

    assert!(matches!(
        registry.register(CollidingImporter, ImporterImplementation::BuiltIn),
        Err(ImporterCatalogError::DuplicateExtensionOwner { .. })
    ));
    assert_eq!(registry.catalog().importers().len(), 1);
    assert_eq!(
        registry
            .resolve(Path::new("assets/example.newfmt"))
            .unwrap()
            .metadata()
            .id,
        "test.new-format"
    );
}

#[test]
fn public_pipeline_reimports_when_an_exact_output_disappears() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let source = assets.join("example.NEWFMT");
    std::fs::write(&source, b"compiled content").unwrap();

    let mut importer_registry = ImporterRegistry::new("acacia-test-engine").unwrap();
    importer_registry
        .register(NewFormatImporter, ImporterImplementation::BuiltIn)
        .unwrap();
    let mut pipeline = importer_registry.into_pipeline(project.path());
    let first = pipeline.import_file(&source).unwrap();
    assert!(first.executed);
    assert_eq!(first.importer_id, "test.new-format");
    assert_eq!(first.artifacts.len(), 1);
    let output_path = first.artifacts[0].output_path.clone();
    assert_eq!(
        first.artifacts[0].object_sha256,
        acacia_asset::hash_bytes(b"compiled content")
    );
    assert_eq!(std::fs::read(&output_path).unwrap(), b"compiled content");

    let skipped = pipeline.import_file(&source).unwrap();
    assert!(skipped.is_skipped());

    std::fs::remove_file(&output_path).unwrap();
    let restored = pipeline.import_file(&source).unwrap();
    assert!(restored.executed);
    let restored_path = pipeline
        .output_path(restored.asset_id)
        .unwrap()
        .expect("restored output");
    assert_eq!(restored_path, output_path);
    assert_eq!(
        restored.artifacts[0].object_sha256,
        first.artifacts[0].object_sha256
    );
    assert_eq!(std::fs::read(restored_path).unwrap(), b"compiled content");
}
