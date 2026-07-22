use super::*;

fn output(profile_name: &str, asset_id: AssetId, dependencies: Vec<AssetId>) -> ManifestOutput {
    ManifestOutput {
        asset_id,
        subasset: None,
        type_name: "TestAsset".to_string(),
        output_path: format!("{profile_name}/{asset_id}.bin"),
        output_hash: format!("hash-{asset_id}"),
        dependencies,
    }
}

fn record(
    source_path: &str,
    profile_name: &str,
    asset_id: AssetId,
    dependencies: Vec<AssetId>,
) -> ImportRecord {
    ImportRecord {
        source_path: source_path.to_string(),
        profile_name: profile_name.to_string(),
        importer_id: "acacia.test".to_string(),
        algorithm_version: "1".to_string(),
        input_fingerprint: format!("fingerprint-{source_path}"),
        fingerprint_inputs: vec![FingerprintInput {
            path: source_path.to_string(),
            content_hash: Some("source-hash".to_string()),
        }],
        dependency_snapshots: dependencies
            .iter()
            .copied()
            .map(|asset_id| DependencySnapshot {
                asset_id,
                output_hash: Some(format!("dependency-{asset_id}")),
            })
            .collect(),
        outputs: vec![output(profile_name, asset_id, dependencies)],
    }
}

#[test]
fn current_schema_round_trips_complete_source_record() {
    let asset_id = AssetId::new();
    let dependency_id = AssetId::new();
    let mut source_record = record(
        "textures\\characters\\..\\hero.png",
        "desktop",
        asset_id,
        vec![dependency_id],
    );
    source_record.outputs[0].subasset = Some("sprite/idle".to_string());
    source_record.fingerprint_inputs.push(FingerprintInput {
        path: "textures/missing.spriteimport".to_string(),
        content_hash: None,
    });

    let mut manifest = ImportManifest::new();
    manifest.upsert(source_record).expect("insert record");
    let serialized = manifest.to_toml().expect("serialize manifest");
    let reparsed = ImportManifest::from_toml(&serialized).expect("parse manifest");
    let parsed = reparsed
        .get_for_profile("textures/hero.png", "desktop")
        .expect("record");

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
fn stale_schema_is_reported_before_record_shape_is_read() {
    let error = ImportManifest::from_toml(
        r#"
schema = 1

[[entries]]
asset_id = "this old shape is intentionally invalid"
"#,
    )
    .expect_err("schema 1 must be rejected");

    assert!(matches!(
        error,
        AssetRegistryError::UnsupportedSchema {
            kind: "import manifest",
            version: 1,
            expected: IMPORT_MANIFEST_SCHEMA,
        }
    ));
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
fn upsert_uses_normalized_source_and_profile_as_identity() {
    let first_id = AssetId::new();
    let second_id = AssetId::new();
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(record("sprites/./hero.png", "desktop", first_id, vec![]))
        .expect("first insert");
    let replaced = manifest
        .upsert(record("sprites\\hero.png", "desktop", second_id, vec![]))
        .expect("replacement")
        .expect("previous record");

    assert_eq!(replaced.outputs[0].asset_id, first_id);
    assert_eq!(manifest.len(), 1);
    assert_eq!(
        manifest
            .get_for_profile("sprites/hero.png", "desktop")
            .expect("current record")
            .outputs[0]
            .asset_id,
        second_id
    );
}

#[test]
fn needs_reimport_checks_importer_version_and_fingerprint() {
    let id = AssetId::new();
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(record("asset.test", "desktop", id, vec![]))
        .expect("insert");

    assert!(!manifest.needs_reimport(
        "asset.test",
        "desktop",
        "acacia.test",
        "1",
        "fingerprint-asset.test"
    ));
    assert!(manifest.needs_reimport(
        "asset.test",
        "desktop",
        "acacia.replacement",
        "1",
        "fingerprint-asset.test"
    ));
    assert!(manifest.needs_reimport(
        "asset.test",
        "desktop",
        "acacia.test",
        "2",
        "fingerprint-asset.test"
    ));
    assert!(manifest.needs_reimport("asset.test", "desktop", "acacia.test", "1", "changed"));
    assert!(manifest.needs_reimport(
        "asset.test",
        "mobile",
        "acacia.test",
        "1",
        "fingerprint-asset.test"
    ));
}

#[test]
fn output_and_reverse_dependency_queries_are_profile_scoped() {
    let dependency = AssetId::new();
    let desktop_dependent = AssetId::new();
    let mobile_dependent = AssetId::new();
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(record(
            "desktop.asset",
            "desktop",
            desktop_dependent,
            vec![dependency],
        ))
        .expect("desktop record");
    manifest
        .upsert(record(
            "mobile.asset",
            "mobile",
            mobile_dependent,
            vec![dependency],
        ))
        .expect("mobile record");

    assert_eq!(
        manifest.dependencies_of(desktop_dependent, "desktop"),
        vec![dependency]
    );
    assert_eq!(
        manifest.dependents_of(dependency, "desktop"),
        vec![desktop_dependent]
    );
    assert_eq!(
        manifest.dependent_sources_of(dependency, "desktop"),
        vec!["desktop.asset"]
    );
    assert!(manifest
        .output_for_profile(mobile_dependent, "desktop")
        .is_none());
}

#[test]
fn duplicate_output_id_in_one_profile_is_rejected() {
    let shared_id = AssetId::new();
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(record("first.asset", "desktop", shared_id, vec![]))
        .expect("first record");
    let error = manifest
        .upsert(record("second.asset", "desktop", shared_id, vec![]))
        .expect_err("duplicate output must fail");

    assert!(matches!(&error, AssetRegistryError::Duplicate(_)));
}

#[test]
fn duplicate_output_path_is_rejected_across_assets_and_profiles() {
    let mut first = record("first.asset", "desktop", AssetId::new(), vec![]);
    first.outputs[0].output_path = "shared/artifact.bin".to_string();
    let mut second = record("second.asset", "mobile", AssetId::new(), vec![]);
    second.outputs[0].output_path = "shared/./artifact.bin".to_string();

    let mut manifest = ImportManifest::new();
    manifest.upsert(first).expect("first output owner");
    let error = manifest
        .upsert(second)
        .expect_err("one cache path cannot have two owners");

    assert!(matches!(&error, AssetRegistryError::Duplicate(_)));
    assert!(error.to_string().contains("manifest output path"));
}

#[test]
fn same_output_id_can_have_profile_specific_artifacts() {
    let shared_id = AssetId::new();
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(record("asset.test", "desktop", shared_id, vec![]))
        .expect("desktop record");
    manifest
        .upsert(record("asset.test", "mobile", shared_id, vec![]))
        .expect("mobile record");

    assert_eq!(manifest.len(), 2);
}

#[test]
fn duplicate_inputs_and_outputs_inside_a_record_are_rejected() {
    let id = AssetId::new();
    let mut duplicate_inputs = record("asset.test", "desktop", id, vec![]);
    duplicate_inputs.fingerprint_inputs.push(FingerprintInput {
        path: "./asset.test".to_string(),
        content_hash: Some("other-hash".to_string()),
    });
    assert!(matches!(
        ImportManifest::new().upsert(duplicate_inputs),
        Err(AssetRegistryError::Duplicate(_))
    ));

    let mut duplicate_outputs = record("asset.test", "desktop", id, vec![]);
    duplicate_outputs
        .outputs
        .push(output("desktop", id, vec![]));
    assert!(matches!(
        ImportManifest::new().upsert(duplicate_outputs),
        Err(AssetRegistryError::Duplicate(_))
    ));

    let mut duplicate_paths = record("asset.test", "desktop", id, vec![]);
    let mut second_output = output("desktop", AssetId::new(), vec![]);
    second_output.output_path = duplicate_paths.outputs[0].output_path.clone();
    duplicate_paths.outputs.push(second_output);
    assert!(matches!(
        ImportManifest::new().upsert(duplicate_paths),
        Err(AssetRegistryError::Duplicate(_))
    ));
}

#[test]
fn dependency_snapshots_must_exactly_cover_output_dependencies() {
    let dependency = AssetId::new();
    let mut missing = record("missing.asset", "desktop", AssetId::new(), vec![dependency]);
    missing.dependency_snapshots.clear();
    assert!(ImportManifest::new().upsert(missing).is_err());

    let mut extra = record("extra.asset", "desktop", AssetId::new(), vec![]);
    extra.dependency_snapshots.push(DependencySnapshot {
        asset_id: dependency,
        output_hash: None,
    });
    assert!(ImportManifest::new().upsert(extra).is_err());
}

#[test]
fn remove_source_returns_every_profile_record() {
    let id = AssetId::new();
    let retained_id = AssetId::new();
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(record("asset.test", "desktop", id, vec![]))
        .expect("desktop record");
    manifest
        .upsert(record("asset.test", "mobile", id, vec![]))
        .expect("mobile record");
    manifest
        .upsert(record("retained.test", "desktop", retained_id, vec![]))
        .expect("retained record");

    let removed = manifest.remove_source("./asset.test");

    assert_eq!(removed.len(), 2);
    assert_eq!(manifest.len(), 1);
    assert!(manifest
        .get_for_profile("retained.test", "desktop")
        .is_some());
}

#[test]
fn serialization_is_deterministic() {
    let first_id = AssetId::new();
    let second_id = AssetId::new();
    let mut first = ImportManifest::new();
    first
        .upsert(record("b.asset", "desktop", second_id, vec![]))
        .expect("b");
    first
        .upsert(record("a.asset", "desktop", first_id, vec![]))
        .expect("a");

    let mut second = ImportManifest::new();
    second
        .upsert(record("a.asset", "desktop", first_id, vec![]))
        .expect("a");
    second
        .upsert(record("b.asset", "desktop", second_id, vec![]))
        .expect("b");

    assert_eq!(
        first.to_toml().expect("first serialization"),
        second.to_toml().expect("second serialization")
    );
}

#[test]
fn duplicate_source_profile_in_file_is_rejected() {
    let source = format!(
        r#"
schema = {IMPORT_MANIFEST_SCHEMA}

[[records]]
source_path = "asset.test"
profile_name = "desktop"
importer_id = "acacia.test"
algorithm_version = "1"
input_fingerprint = "one"
fingerprint_inputs = []
dependency_snapshots = []
outputs = []

[[records]]
source_path = "./asset.test"
profile_name = "desktop"
importer_id = "acacia.test"
algorithm_version = "1"
input_fingerprint = "two"
fingerprint_inputs = []
dependency_snapshots = []
outputs = []
"#
    );

    assert!(matches!(
        ImportManifest::from_toml(&source),
        Err(AssetRegistryError::Duplicate(_))
    ));
}

#[test]
fn unknown_current_schema_fields_are_rejected() {
    let manifest = ImportManifest::new();
    let serialized = manifest.to_toml().expect("serialize");
    let with_unknown = serialized.replace(
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}"),
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}\nunknown = true"),
    );

    assert!(ImportManifest::from_toml(&with_unknown).is_err());
}

#[test]
fn empty_manifest_round_trips() {
    let serialized = ImportManifest::new().to_toml().expect("serialize");
    let parsed = ImportManifest::from_toml(&serialized).expect("parse");
    assert!(parsed.is_empty());
}

#[test]
fn read_import_output_uses_exact_recorded_path_and_verifies_hash() {
    let cache = tempfile::tempdir().unwrap();
    let profile_dir = cache.path().join("desktop");
    std::fs::create_dir_all(&profile_dir).unwrap();
    let asset_id = AssetId::new();
    let output_path = profile_dir.join("artifact.with-new-extension");
    std::fs::write(&output_path, b"recorded bytes").unwrap();

    let mut source_record = record("assets/source.newtype", "desktop", asset_id, Vec::new());
    source_record.outputs[0].output_path = output_path.to_string_lossy().to_string();
    source_record.outputs[0].output_hash = crate::hash_file(&output_path).unwrap();
    let mut manifest = ImportManifest::new();
    manifest.upsert(source_record).unwrap();
    std::fs::write(
        cache.path().join("import.manifest"),
        manifest.to_toml().unwrap(),
    )
    .unwrap();

    assert_eq!(
        read_import_output(cache.path(), "desktop", asset_id)
            .unwrap()
            .unwrap(),
        b"recorded bytes"
    );

    std::fs::write(&output_path, b"tampered bytes").unwrap();
    assert!(read_import_output(cache.path(), "desktop", asset_id).is_err());
}

#[test]
fn read_import_output_rejects_recorded_paths_outside_cache() {
    let cache = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let output_path = outside.path().join("artifact.data");
    std::fs::write(&output_path, b"outside").unwrap();

    let mut source_record = record("assets/source.newtype", "desktop", asset_id, Vec::new());
    source_record.outputs[0].output_path = output_path.to_string_lossy().to_string();
    source_record.outputs[0].output_hash = crate::hash_file(&output_path).unwrap();
    let mut manifest = ImportManifest::new();
    manifest.upsert(source_record).unwrap();
    std::fs::write(
        cache.path().join("import.manifest"),
        manifest.to_toml().unwrap(),
    )
    .unwrap();

    assert!(read_import_output(cache.path(), "desktop", asset_id).is_err());
}

#[test]
fn exact_output_validation_rejects_another_profile_directory() {
    let cache = tempfile::tempdir().unwrap();
    let mobile_dir = cache.path().join("mobile");
    std::fs::create_dir_all(&mobile_dir).unwrap();
    let asset_id = AssetId::new();
    let output_path = mobile_dir.join("desktop-record.bin");
    std::fs::write(&output_path, b"wrong profile").unwrap();

    let mut source_record = record("assets/source.test", "desktop", asset_id, Vec::new());
    source_record.outputs[0].output_path = output_path.to_string_lossy().to_string();
    source_record.outputs[0].output_hash = crate::hash_file(&output_path).unwrap();
    assert!(!import_record_outputs_are_valid(cache.path(), &source_record).unwrap());
}

#[cfg(unix)]
#[test]
fn exact_output_validation_accepts_a_canonical_equivalent_cache_path() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    let profile_dir = cache.join("desktop");
    std::fs::create_dir_all(&profile_dir).unwrap();
    let cache_alias = temp.path().join("cache-alias");
    std::os::unix::fs::symlink(&cache, &cache_alias).unwrap();
    let asset_id = AssetId::new();
    let output_path = profile_dir.join("artifact.bin");
    std::fs::write(&output_path, b"artifact").unwrap();

    let mut source_record = record("assets/source.test", "desktop", asset_id, Vec::new());
    source_record.outputs[0].output_path = cache_alias
        .join("desktop/artifact.bin")
        .to_string_lossy()
        .to_string();
    source_record.outputs[0].output_hash = crate::hash_file(&output_path).unwrap();

    assert!(import_record_outputs_are_valid(&cache, &source_record).unwrap());
}
