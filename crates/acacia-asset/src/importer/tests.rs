use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use acacia_core::AssetId;

use super::*;
use crate::{AssetKey, ImportExecuteRequest, ImportTarget, ImporterSettings};

struct CopyImporter;

impl Importer for CopyImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test-copy",
            "1",
            "acacia-core",
            ["bin", "raw"],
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
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source = std::fs::read(request.source_path())?;
        let output_path = format!("{}/{}.out", request.output_dir(), request.asset_id());
        std::fs::create_dir_all(request.output_dir())?;
        let mut file = std::fs::File::create(&output_path)?;
        file.write_all(&source)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "BinaryAsset",
            output_path,
            request.dependencies().to_vec(),
        ))
    }
}

fn execute_request(
    asset_id: AssetId,
    source_path: &str,
    output_dir: &str,
    source_key: AssetKey,
    mut asset_ids_by_key: BTreeMap<AssetKey, AssetId>,
) -> ImportExecuteRequest {
    asset_ids_by_key.insert(source_key.clone(), asset_id);
    let references = asset_ids_by_key
        .keys()
        .filter(|key| *key != &source_key)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let analyze_request = ImportAnalyzeRequest::new(
        asset_id,
        source_key,
        source_path,
        "/project",
        ImporterSettings::empty(),
        ImportTarget::default(),
        asset_ids_by_key,
    )
    .unwrap();
    let analysis = ImportAnalysis::new("test")
        .unwrap()
        .with_resolved_asset_references(&analyze_request, references)
        .unwrap();
    ImportExecuteRequest::from_analysis(&analyze_request, &analysis, output_dir).unwrap()
}

#[test]
fn importer_analysis_contains_explicit_identity_salt() {
    let importer = CopyImporter;
    let asset_id = AssetId::new();
    let source_key = AssetKey::project("assets/anything.bin").unwrap();
    let analysis = importer
        .analyze(
            &ImportAnalyzeRequest::new(
                asset_id,
                source_key.clone(),
                "/tmp/anything.bin",
                "/tmp",
                importer.settings_schema().defaults(),
                ImportTarget::default(),
                BTreeMap::from([(source_key, asset_id)]),
            )
            .unwrap(),
        )
        .unwrap();
    assert_eq!(analysis.identity_salt(), "1");
    assert!(analysis.fingerprint_inputs().is_empty());
}

#[test]
fn execute_request_can_be_created() {
    let id = AssetId::new();
    let request = execute_request(
        id,
        "assets/test.bin",
        "/project/.acacia/imports/staging",
        AssetKey::project("assets/test.bin").unwrap(),
        BTreeMap::new(),
    );
    assert_eq!(request.source_path(), "assets/test.bin");
    assert_eq!(request.output_dir(), "/project/.acacia/imports/staging");
    assert!(request.dependencies().is_empty());
    assert_eq!(request.target().role(), crate::ImportRole::Editor);
}

#[test]
fn execute_request_output_path_joins_output_directory() {
    let id = AssetId::new();
    let request = execute_request(
        id,
        "src.bin",
        "/tmp/output",
        AssetKey::project("assets/src.bin").unwrap(),
        BTreeMap::new(),
    );
    assert_eq!(
        request.output_path(id),
        Path::new("/tmp/output")
            .join(format!("{id}.bin"))
            .to_string_lossy()
            .to_string(),
        "output_path must be rooted in the private output directory"
    );
}

#[test]
fn execute_request_derives_subassets_without_registry_map_reuse() {
    let source_id = AssetId::new();
    let registered_subasset_id = AssetId::new();
    let source_key = AssetKey::project("assets/sprites/agent.png").unwrap();
    let subasset_key = source_key.with_subasset("sprite/idle_down_0").unwrap();
    let request = execute_request(
        source_id,
        "/project/assets/sprites/agent.png",
        "/tmp/output",
        source_key,
        BTreeMap::from([(subasset_key, registered_subasset_id)]),
    );

    assert_eq!(
        request.subasset_id("sprite/idle_down_0").unwrap(),
        AssetId::subasset(source_id, "sprite/idle_down_0")
    );
    assert_eq!(
        request.subasset_id("sprite/new_frame").unwrap(),
        AssetId::subasset(source_id, "sprite/new_frame")
    );
}

#[test]
fn execute_request_resolves_the_analysis_declared_canonical_reference() {
    let source_id = AssetId::new();
    let source_key = AssetKey::project("assets/models/hero.fbx").unwrap();
    let texture_id = AssetId::new();
    let texture_key = AssetKey::project("assets/textures/hair.png").unwrap();
    let request = execute_request(
        source_id,
        "/project/assets/models/hero.fbx",
        "/tmp/output",
        source_key,
        BTreeMap::from([(texture_key, texture_id)]),
    );

    assert_eq!(
        request.resolve_asset_reference("project://assets/textures/hair.png"),
        Some(texture_id)
    );
}

fn catalog_entry(
    id: &str,
    algorithm_identity: &str,
    package: &str,
    extensions: &[&str],
) -> ImporterCatalogEntry {
    ImporterCatalogEntry::new(
        ImporterMetadata::new(
            id,
            algorithm_identity,
            package,
            extensions,
            ImportStage::Source,
        ),
        ImporterSettingsSchema::empty(),
    )
}

#[test]
fn catalog_canonicalizes_extensions_and_importer_order() {
    let catalog = ImporterCatalog::new(vec![
        catalog_entry("z-importer", "z1", "package-z", &["TXT", "bin"]),
        catalog_entry("a-importer", "a1", "package-a", &["PNG"]),
    ])
    .unwrap();

    assert_eq!(catalog.importers()[0].metadata().id, "a-importer");
    assert_eq!(catalog.importers()[0].metadata().extensions, ["png"]);
    assert_eq!(catalog.importers()[1].metadata().extensions, ["bin", "txt"]);
}

#[test]
fn catalog_rejects_noncanonical_identity_and_ownership_conflicts() {
    assert_eq!(
        ImporterCatalog::new(vec![catalog_entry("Uppercase", "1", "package", &["bin"])])
            .unwrap_err(),
        ImporterCatalogError::MalformedId {
            id: "Uppercase".to_string()
        }
    );
    assert_eq!(
        ImporterCatalog::new(vec![catalog_entry("importer", "", "package", &["bin"])]).unwrap_err(),
        ImporterCatalogError::EmptyAlgorithmIdentity {
            id: "importer".to_string()
        }
    );
    assert!(matches!(
        ImporterCatalog::new(vec![
            catalog_entry("first", "1", "package", &["BIN"]),
            catalog_entry("second", "1", "package", &["bin"]),
        ]),
        Err(ImporterCatalogError::DuplicateExtensionOwner {
            extension,
            owner_id,
            contender_id,
        }) if extension == "bin" && owner_id == "first" && contender_id == "second"
    ));
}
