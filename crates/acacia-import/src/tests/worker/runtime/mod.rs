use std::collections::{BTreeMap, HashMap};

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportResult, ImportStage, ImportTarget, ImportValidateSettingsRequest, Importer,
    ImporterCatalog, ImporterImplementation, ImporterMetadata, ImporterRequest,
};
use acacia_core::AssetId;
use acacia_dylib::FunctionRegistry;
use acacia_import_protocol::{
    ImportFailureContext, ImportFailureKind, ImporterInvocation, ImporterInvocationOutcome,
};

use super::WorkerRuntime;

#[cfg(feature = "acacia-ui")]
mod source_scope;

const IMPORTER_ID: &str = "rejecting-settings";

struct RejectingSettingsImporter;

impl Importer for RejectingSettingsImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            IMPORTER_ID,
            "v1",
            "acacia-test-import-rejecting-settings",
            ["reject"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn validate_settings(
        &self,
        _request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        Err(AssetRegistryError::Import(
            "settings rejected by fixture".to_owned(),
        ))
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(
        &self,
        _request: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        panic!("settings rejection fixture must never execute")
    }
}

#[test]
fn settings_validation_rejection_preserves_source_key() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let source_path = assets.join("rejected.reject");
    std::fs::write(&source_path, b"source").unwrap();
    let source_key = AssetKey::project("rejected.reject").unwrap();
    let asset_id = AssetId::new();
    let target = ImportTarget::default();
    let request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source_path.to_string_lossy(),
        assets.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
        target.clone(),
        BTreeMap::from([(source_key.clone(), asset_id)]),
    )
    .unwrap();
    let mut runtime = WorkerRuntime {
        target,
        engine_identity: "acacia-test-engine".to_owned(),
        importers: Vec::new(),
        importer_indices: HashMap::new(),
        typed_data: acacia_import_core::typed_data::TypedDataImporters::reserved(),
        catalog: ImporterCatalog::empty(),
        _libraries: FunctionRegistry::new(),
    };
    runtime
        .register(RejectingSettingsImporter, ImporterImplementation::BuiltIn)
        .unwrap();
    let invocation =
        ImporterInvocation::new(1, IMPORTER_ID, ImporterRequest::Analyze(request)).unwrap();

    let ImporterInvocationOutcome::Failed(failure) = runtime.invoke(invocation, &mut ()) else {
        panic!("semantic settings validation must reject the analysis invocation");
    };

    assert_eq!(failure.kind(), ImportFailureKind::ImporterRejected);
    let ImportFailureContext::Source {
        source_key: failure_source_key,
        ..
    } = failure.context()
    else {
        panic!("settings rejection must retain source failure context");
    };
    assert_eq!(failure_source_key, &Some(source_key));
}

#[test]
fn a_typed_importer_refusal_names_its_source_field_in_the_failure() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let source_path = assets.join("material.acaciadata");
    std::fs::write(
        &source_path,
        "type = \"acacia.material.materialshader\"\nschema = 1\n\
         shader = \"project://assets/missing.wgsl\"\n",
    )
    .unwrap();
    let source_key = AssetKey::project("material.acaciadata").unwrap();
    let asset_id = AssetId::new();
    let target = ImportTarget::default();
    let request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source_path.to_string_lossy(),
        assets.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
        target.clone(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();
    let mut runtime = WorkerRuntime {
        target,
        engine_identity: "acacia-test-engine".to_owned(),
        importers: Vec::new(),
        importer_indices: HashMap::new(),
        typed_data: acacia_import_core::typed_data::TypedDataImporters::reserved(),
        catalog: ImporterCatalog::empty(),
        _libraries: FunctionRegistry::new(),
    };
    runtime
        .register(
            crate::acaciadata_importer::AcaciaDataImporter::test_default(),
            ImporterImplementation::BuiltIn,
        )
        .unwrap();
    let invocation =
        ImporterInvocation::new(1, "acaciadata", ImporterRequest::Analyze(request)).unwrap();

    let ImporterInvocationOutcome::Failed(failure) = runtime.invoke(invocation, &mut ()) else {
        panic!("a reference to no asset must fail the analysis");
    };

    assert_eq!(failure.kind(), ImportFailureKind::ImporterRejected);
    assert_eq!(failure.field(), Some("shader"), "{failure}");
}
