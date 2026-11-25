use std::collections::{BTreeMap, HashMap};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest,
    ImportProgressSink, ImportResult, ImportStage, ImportTarget, Importer, ImporterCatalog,
    ImporterImplementation, ImporterMetadata, ImporterRequest, ImporterSettingsSchema,
};
use acacia_core::AssetId;
use acacia_dylib::FunctionRegistry;
use acacia_import_core::typed_data::TypedDataImporters;
use acacia_import_protocol::{ImporterInvocation, ImporterInvocationOutcome};

use super::*;

const PACKAGE: &str = "acacia-test-import-source-scope";

struct ScopedImporter {
    id: &'static str,
    extensions: &'static [&'static str],
}

impl Importer for ScopedImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            self.id,
            "v1",
            PACKAGE,
            self.extensions.iter().copied(),
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(ImportAnalysis::new("v1")?)
    }

    fn execute(
        &self,
        _request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        panic!("source-scope fixtures only analyze")
    }
}

fn scoped_runtime(script_crates: Vec<AssetKey>) -> WorkerRuntime {
    let mut runtime = WorkerRuntime {
        target: ImportTarget::editor(),
        engine_identity: "acacia-test-engine".to_owned(),
        importers: Vec::new(),
        importer_indices: HashMap::new(),
        typed_data: TypedDataImporters::reserved(),
        catalog: ImporterCatalog::empty(),
        _libraries: FunctionRegistry::new(),
    };
    for importer in [
        ScopedImporter {
            id: "source-document",
            extensions: &["document"],
        },
        ScopedImporter {
            id: "source-copy",
            extensions: &["css", "copy"],
        },
    ] {
        runtime
            .register(importer, ImporterImplementation::BuiltIn)
            .unwrap();
    }
    let entries = runtime
        .catalog
        .clone()
        .into_importers()
        .into_iter()
        .map(|entry| {
            if entry.metadata().id == "source-document" {
                let extensions = entry.metadata().extensions.clone();
                entry.with_editor_only_extensions(extensions).unwrap()
            } else if entry.metadata().id == "source-copy" {
                entry
                    .with_editor_only_extensions(vec!["css".to_owned()])
                    .unwrap()
            } else {
                entry
            }
        })
        .collect();
    runtime.catalog = ImporterCatalog::new(entries)
        .unwrap()
        .with_script_crates(script_crates)
        .unwrap();
    runtime
}

fn analyze_request(assets: &std::path::Path, target: &ImportTarget, file: &str) -> ImporterRequest {
    let path = assets.join(file);
    std::fs::write(&path, "fixture").unwrap();
    let key = AssetKey::project(file).unwrap();
    let id = AssetId::new();
    ImporterRequest::Analyze(
        ImportAnalyzeRequest::new(
            id,
            key.clone(),
            path.to_string_lossy(),
            assets.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            target.clone(),
            BTreeMap::from([(key, id)]),
        )
        .unwrap(),
    )
}

#[test]
fn editor_scoped_importers_reject_game_sources_even_when_invoked_by_id() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let runtime = scoped_runtime(Vec::new());
    let target = ImportTarget::editor();
    for (importer, file) in [
        ("source-document", "game.document"),
        ("source-copy", "game.css"),
    ] {
        let invocation =
            ImporterInvocation::new(1, importer, analyze_request(&assets, &target, file)).unwrap();
        let ImporterInvocationOutcome::Failed(failure) = runtime.invoke(invocation, &mut ()) else {
            panic!("{importer} accepted a game source outside its editor-folder scope");
        };
        assert_eq!(failure.kind(), ImportFailureKind::InvalidAction);
        assert!(failure.message().contains("scope"), "{failure}");
    }
}

#[test]
fn importers_reject_sources_inside_a_script_crate_even_when_invoked_by_id() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    for directory in ["scripts/rust/tests/editor", "scripts/rust/target"] {
        std::fs::create_dir_all(assets.join(directory)).unwrap();
    }
    let crates = vec![AssetKey::project("scripts/rust").unwrap()];
    let runtime = scoped_runtime(crates.clone());
    assert_eq!(runtime.catalog().script_crates(), crates);
    let target = ImportTarget::editor();
    for (importer, file, in_crate) in [
        (
            "source-document",
            "scripts/rust/tests/editor/Stats.document",
            true,
        ),
        ("source-copy", "scripts/rust/target/baseline.copy", true),
        ("source-copy", "scripts/rust.copy", false),
    ] {
        let invocation =
            ImporterInvocation::new(1, importer, analyze_request(&assets, &target, file)).unwrap();
        match runtime.invoke(invocation, &mut ()) {
            ImporterInvocationOutcome::Failed(failure) => {
                assert!(in_crate, "{importer} rejected {file}: {failure}");
                assert_eq!(failure.kind(), ImportFailureKind::InvalidAction);
                assert!(failure.message().contains("scope"), "{failure}");
            }
            ImporterInvocationOutcome::Completed(_) => {
                assert!(
                    !in_crate,
                    "{importer} accepted {file} inside a script crate"
                );
            }
        }
    }
}
