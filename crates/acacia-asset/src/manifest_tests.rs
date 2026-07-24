use super::*;
use crate::{hash_bytes, ImportTarget};

fn output(asset_id: AssetId, dependencies: Vec<AssetId>) -> ManifestOutput {
    ManifestOutput {
        asset_id,
        subasset: None,
        type_name: "TestAsset".to_string(),
        object_sha256: hash_bytes(asset_id.to_string().as_bytes()),
        dependencies,
    }
}

fn record(source_path: &str, asset_id: AssetId, dependencies: Vec<AssetId>) -> ImportRecord {
    ImportRecord {
        source_path: source_path.to_string(),
        importer_id: "acacia.test".to_string(),
        algorithm_version: "1".to_string(),
        input_fingerprint: hash_bytes(format!("fingerprint-{source_path}").as_bytes()),
        fingerprint_inputs: vec![FingerprintInput {
            path: source_path.to_string(),
            content_hash: Some(hash_bytes(b"source-hash")),
        }],
        dependency_snapshots: dependencies
            .iter()
            .copied()
            .map(|asset_id| DependencySnapshot {
                asset_id,
                object_sha256: Some(hash_bytes(format!("dependency-{asset_id}").as_bytes())),
            })
            .collect(),
        outputs: vec![output(asset_id, dependencies)],
    }
}

#[test]
fn current_schema_round_trips_complete_source_record() {
    let asset_id = AssetId::new();
    let dependency_id = AssetId::new();
    let mut source_record = record(
        "textures\\characters\\..\\hero.png",
        asset_id,
        vec![dependency_id],
    );
    source_record.outputs[0].subasset = Some("sprite/idle".to_string());
    source_record.fingerprint_inputs.push(FingerprintInput {
        path: "textures/missing.input".to_string(),
        content_hash: None,
    });

    let mut manifest = ImportManifest::new(ImportTarget::default());
    manifest.upsert(source_record).expect("insert record");
    let serialized = manifest.to_toml().expect("serialize manifest");
    let reparsed = ImportManifest::from_toml(&serialized).expect("parse manifest");
    let parsed = reparsed.get("textures/hero.png").expect("record");

    assert_eq!(parsed.source_path, "textures/hero.png");
    assert_eq!(parsed.importer_id, "acacia.test");
    assert_eq!(parsed.algorithm_version, "1");
    assert_eq!(parsed.outputs.len(), 1);
    assert_eq!(parsed.outputs[0].subasset.as_deref(), Some("sprite/idle"));
    assert_eq!(parsed.outputs[0].dependencies, vec![dependency_id]);
    assert!(parsed
        .fingerprint_inputs
        .iter()
        .any(|input| input.content_hash.is_none()));
}

#[test]
fn manifest_output_serializes_the_object_digest_reference() {
    let mut manifest = ImportManifest::new(ImportTarget::default());
    manifest
        .upsert(record("asset.test", AssetId::new(), vec![]))
        .expect("record");
    let serialized = manifest.to_toml().expect("manifest");

    assert!(serialized.contains("object_sha256 = "));
    let parsed = ImportManifest::from_toml(&serialized).expect("parse manifest");
    assert_eq!(
        parsed
            .get("asset.test")
            .expect("record")
            .outputs
            .first()
            .expect("output")
            .object_sha256,
        manifest
            .get("asset.test")
            .expect("record")
            .outputs
            .first()
            .expect("output")
            .object_sha256
    );
}

#[test]
fn source_paths_normalize_without_changing_case() {
    assert_eq!(
        normalize_manifest_path("Characters\\Hero\\.\\..\\HERO.png").expect("normalize"),
        "Characters/HERO.png"
    );
    assert_eq!(
        normalize_manifest_path("../shared/./image.png").expect("normalize"),
        "../shared/image.png"
    );
    assert_eq!(
        normalize_manifest_path("//server/assets/../hero.png").expect("normalize"),
        "//server/hero.png"
    );
}

#[test]
fn upsert_uses_normalized_source_as_identity() {
    let first_id = AssetId::new();
    let second_id = AssetId::new();
    let mut manifest = ImportManifest::new(ImportTarget::default());
    manifest
        .upsert(record("sprites/./hero.png", first_id, vec![]))
        .expect("first insert");
    let replaced = manifest
        .upsert(record("sprites\\hero.png", second_id, vec![]))
        .expect("replacement")
        .expect("previous record");

    assert_eq!(replaced.outputs[0].asset_id, first_id);
    assert_eq!(manifest.len(), 1);
    assert_eq!(
        manifest
            .get("sprites/hero.png")
            .expect("current record")
            .outputs[0]
            .asset_id,
        second_id
    );
}

#[test]
fn needs_reimport_checks_importer_version_and_fingerprint() {
    let id = AssetId::new();
    let mut manifest = ImportManifest::new(ImportTarget::default());
    manifest
        .upsert(record("asset.test", id, vec![]))
        .expect("insert");

    let fingerprint = hash_bytes(b"fingerprint-asset.test");
    assert!(!manifest.needs_reimport("asset.test", "acacia.test", "1", &fingerprint));
    assert!(manifest.needs_reimport("asset.test", "acacia.replacement", "1", &fingerprint));
    assert!(manifest.needs_reimport("asset.test", "acacia.test", "2", &fingerprint));
    assert!(manifest.needs_reimport("asset.test", "acacia.test", "1", &hash_bytes(b"changed")));
}

#[test]
fn output_and_reverse_dependency_queries_are_manifest_scoped() {
    let dependency = AssetId::new();
    let dependent = AssetId::new();
    let mut manifest = ImportManifest::new(ImportTarget::default());
    manifest
        .upsert(record("dependent.asset", dependent, vec![dependency]))
        .expect("dependent record");

    assert_eq!(manifest.dependencies_of(dependent), vec![dependency]);
    assert_eq!(manifest.dependents_of(dependency), vec![dependent]);
    assert_eq!(
        manifest.dependent_sources_of(dependency),
        vec!["dependent.asset"]
    );
}

#[test]
fn duplicate_output_id_is_rejected() {
    let shared_id = AssetId::new();
    let mut manifest = ImportManifest::new(ImportTarget::default());
    manifest
        .upsert(record("first.asset", shared_id, vec![]))
        .expect("first record");
    let error = manifest
        .upsert(record("second.asset", shared_id, vec![]))
        .expect_err("duplicate output must fail");

    assert!(matches!(&error, AssetRegistryError::Duplicate(_)));
}

#[test]
fn identical_object_digest_is_allowed_across_assets() {
    let first = record("first.asset", AssetId::new(), vec![]);
    let mut second = record("second.asset", AssetId::new(), vec![]);
    second.outputs[0].object_sha256 = first.outputs[0].object_sha256.clone();

    let mut manifest = ImportManifest::new(ImportTarget::default());
    manifest.upsert(first).expect("first output owner");
    manifest
        .upsert(second)
        .expect("immutable objects may be shared");
    assert_eq!(manifest.len(), 2);
}

#[test]
fn duplicate_inputs_and_outputs_inside_a_record_are_rejected() {
    let id = AssetId::new();
    let mut duplicate_inputs = record("asset.test", id, vec![]);
    duplicate_inputs.fingerprint_inputs.push(FingerprintInput {
        path: "./asset.test".to_string(),
        content_hash: Some(hash_bytes(b"other-hash")),
    });
    assert!(matches!(
        ImportManifest::new(ImportTarget::default()).upsert(duplicate_inputs),
        Err(AssetRegistryError::Duplicate(_))
    ));

    let mut duplicate_outputs = record("asset.test", id, vec![]);
    duplicate_outputs.outputs.push(output(id, vec![]));
    assert!(matches!(
        ImportManifest::new(ImportTarget::default()).upsert(duplicate_outputs),
        Err(AssetRegistryError::Duplicate(_))
    ));

    let mut shared_object = record("asset.test", id, vec![]);
    let mut second_output = output(AssetId::new(), vec![]);
    second_output.object_sha256 = shared_object.outputs[0].object_sha256.clone();
    shared_object.outputs.push(second_output);
    ImportManifest::new(ImportTarget::default())
        .upsert(shared_object)
        .expect("one record may reference one immutable object more than once");
}

#[test]
fn dependency_snapshots_must_exactly_cover_output_dependencies() {
    let dependency = AssetId::new();
    let mut missing = record("missing.asset", AssetId::new(), vec![dependency]);
    missing.dependency_snapshots.clear();
    assert!(ImportManifest::new(ImportTarget::default())
        .upsert(missing)
        .is_err());

    let mut extra = record("extra.asset", AssetId::new(), vec![]);
    extra.dependency_snapshots.push(DependencySnapshot {
        asset_id: dependency,
        object_sha256: None,
    });
    assert!(ImportManifest::new(ImportTarget::default())
        .upsert(extra)
        .is_err());
}

#[test]
fn remove_source_returns_the_target_record() {
    let id = AssetId::new();
    let retained_id = AssetId::new();
    let mut manifest = ImportManifest::new(ImportTarget::default());
    manifest
        .upsert(record("asset.test", id, vec![]))
        .expect("target record");
    manifest
        .upsert(record("retained.test", retained_id, vec![]))
        .expect("retained record");

    let removed = manifest.remove_source("./asset.test");

    assert_eq!(removed.expect("removed record").outputs[0].asset_id, id);
    assert_eq!(manifest.len(), 1);
    assert!(manifest.get("retained.test").is_some());
}

#[test]
fn serialization_is_deterministic() {
    let first_id = AssetId::new();
    let second_id = AssetId::new();
    let mut first = ImportManifest::new(ImportTarget::default());
    first
        .upsert(record("b.asset", second_id, vec![]))
        .expect("b");
    first
        .upsert(record("a.asset", first_id, vec![]))
        .expect("a");

    let mut second = ImportManifest::new(ImportTarget::default());
    second
        .upsert(record("a.asset", first_id, vec![]))
        .expect("a");
    second
        .upsert(record("b.asset", second_id, vec![]))
        .expect("b");

    assert_eq!(
        first.to_toml().expect("first serialization"),
        second.to_toml().expect("second serialization")
    );
}

#[test]
fn duplicate_source_in_file_is_rejected() {
    let source = format!(
        r#"
schema = {IMPORT_MANIFEST_SCHEMA}

[target]
platform = "linux"
architecture = "x86_64"
role = "client"
texture_format = "bc"
max_texture_size = 4096

[[records]]
source_path = "asset.test"
importer_id = "acacia.test"
algorithm_version = "1"
input_fingerprint = "{first_fingerprint}"
fingerprint_inputs = []
dependency_snapshots = []
outputs = []

[[records]]
source_path = "./asset.test"
importer_id = "acacia.test"
algorithm_version = "1"
input_fingerprint = "{second_fingerprint}"
fingerprint_inputs = []
dependency_snapshots = []
outputs = []
"#,
        first_fingerprint = hash_bytes(b"one"),
        second_fingerprint = hash_bytes(b"two"),
    );

    assert!(matches!(
        ImportManifest::from_toml(&source),
        Err(AssetRegistryError::Duplicate(_))
    ));
}

#[test]
fn unknown_current_schema_fields_are_rejected() {
    let manifest = ImportManifest::new(ImportTarget::default());
    let serialized = manifest.to_toml().expect("serialize");
    let with_unknown = serialized.replace(
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}"),
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}\nunknown = true"),
    );

    assert!(ImportManifest::from_toml(&with_unknown).is_err());
}

#[test]
fn empty_manifest_round_trips() {
    let serialized = ImportManifest::new(ImportTarget::default())
        .to_toml()
        .expect("serialize");
    let parsed = ImportManifest::from_toml(&serialized).expect("parse");
    assert!(parsed.is_empty());
}
