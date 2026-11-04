use super::*;
use crate::{
    ImportActionIdentity, ImportPrimaryInput, ImportRole, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, hash_bytes,
};

fn action(
    source: &str,
    asset_id: AssetId,
    target: ImportTarget,
    dependencies: Vec<AssetId>,
) -> ImportActionIdentity {
    ImportActionIdentity::new(
        ImportPrimaryInput::new(
            asset_id,
            AssetKey::project(source).unwrap(),
            hash_bytes(format!("source:{source}").as_bytes()),
        )
        .unwrap(),
        Vec::new(),
        dependencies
            .into_iter()
            .map(|asset_id| ImportAssetDependency::new(asset_id, None, Vec::new()).unwrap())
            .collect(),
        ImporterSettings::empty(),
        target,
        ImporterActionIdentity::new(
            "acacia.test",
            "1",
            "default",
            "acacia-asset",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap()
}

fn output(asset_id: AssetId, dependencies: Vec<AssetId>) -> ManifestOutput {
    ManifestOutput {
        asset_id,
        subasset: None,
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(asset_id.to_string().as_bytes()),
        dependencies,
    }
}

fn record(
    source: &str,
    asset_id: AssetId,
    target: ImportTarget,
    dependencies: Vec<AssetId>,
) -> ImportRecord {
    ImportRecord {
        action: action(source, asset_id, target, dependencies.clone()),
        outputs: vec![output(asset_id, dependencies)],
    }
}

#[test]
fn current_schema_round_trips_complete_action_record() {
    let target = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    let asset_id = AssetId::new();
    let dependency_id = AssetId::new();
    let mut source_record = record(
        "textures/hero.png",
        asset_id,
        target.clone(),
        vec![dependency_id],
    );
    let fragment = "sprite/idle";
    let subasset_id = AssetId::subasset(asset_id, fragment);
    source_record.outputs.push(ManifestOutput {
        asset_id: subasset_id,
        subasset: Some(fragment.to_owned()),
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(b"sprite/idle"),
        dependencies: vec![asset_id],
    });

    let mut manifest = ImportManifest::new(target);
    manifest.upsert(source_record.clone()).unwrap();
    let serialized = manifest.to_toml().unwrap();
    let reparsed = ImportManifest::from_toml(&serialized).unwrap();
    let parsed = reparsed
        .get(source_record.action.primary().source_key())
        .unwrap();

    assert_eq!(parsed.action, source_record.action);
    assert!(parsed.outputs.iter().any(|output| {
        output.asset_id == subasset_id && output.subasset.as_deref() == Some(fragment)
    }));
    assert_eq!(
        parsed
            .outputs
            .iter()
            .find(|output| output.asset_id == asset_id)
            .unwrap()
            .dependencies,
        vec![dependency_id]
    );
    assert!(serialized.contains("object_sha256 = "));
}

#[test]
fn manifest_output_requires_a_nonnull_digest() {
    let original = output(AssetId::new(), Vec::new());
    let mut encoded = serde_json::to_value(&original).unwrap();
    assert_eq!(
        encoded["object_sha256"],
        serde_json::json!(original.object_sha256.as_str())
    );
    assert_eq!(
        serde_json::from_value::<ManifestOutput>(encoded.clone()).unwrap(),
        original
    );

    encoded["object_sha256"] = serde_json::Value::Null;
    assert_eq!(
        serde_json::from_value::<ManifestOutput>(encoded.clone())
            .unwrap_err()
            .to_string(),
        "invalid type: null, expected a string"
    );

    encoded.as_object_mut().unwrap().remove("object_sha256");
    assert_eq!(
        serde_json::from_value::<ManifestOutput>(encoded)
            .unwrap_err()
            .to_string(),
        "missing field `object_sha256`"
    );
}

#[test]
fn exact_action_equality_controls_manifest_reuse() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let current = action("asset.test", id, target.clone(), Vec::new());
    let mut manifest = ImportManifest::new(target.clone());
    manifest
        .upsert(ImportRecord {
            action: current.clone(),
            outputs: vec![output(id, Vec::new())],
        })
        .unwrap();

    assert!(manifest.matches_action(&current));
    let changed = ImportActionIdentity::new(
        current.primary().clone(),
        current.source_inputs().to_vec(),
        current.asset_dependencies().to_vec(),
        current.settings().clone(),
        target,
        ImporterActionIdentity::new(
            "acacia.test",
            "1",
            "changed",
            "acacia-asset",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(!manifest.matches_action(&changed));
}

#[test]
fn manifest_rejects_action_for_another_exact_target() {
    let client = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    let server = ImportTarget::standard("linux", ImportRole::Server).unwrap();
    let record = record("asset.test", AssetId::new(), server, Vec::new());

    assert!(ImportManifest::new(client).upsert(record).is_err());
}

#[test]
fn manifest_requires_exactly_one_fragmentless_primary_output() {
    let target = ImportTarget::default();
    let primary_id = AssetId::new();
    let mut missing = record("missing.asset", primary_id, target.clone(), Vec::new());
    missing.outputs.clear();
    assert!(ImportManifest::new(target.clone()).upsert(missing).is_err());

    let mut duplicate = record("duplicate.asset", primary_id, target.clone(), Vec::new());
    duplicate.outputs.push(output(primary_id, Vec::new()));
    assert!(
        ImportManifest::new(target.clone())
            .upsert(duplicate)
            .is_err()
    );

    let mut mislabeled = record("mislabeled.asset", primary_id, target.clone(), Vec::new());
    mislabeled.outputs[0].subasset = Some("sprite/idle".to_owned());
    assert!(ImportManifest::new(target).upsert(mislabeled).is_err());
}

#[test]
fn manifest_requires_canonical_subasset_fragment_and_derived_asset_id_pairs() {
    let target = ImportTarget::default();
    let primary_id = AssetId::new();
    let fragment = "sprite/idle";
    let mut valid = record("valid.asset", primary_id, target.clone(), Vec::new());
    valid.outputs.push(ManifestOutput {
        asset_id: AssetId::subasset(primary_id, fragment),
        subasset: Some(fragment.to_owned()),
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(b"valid subasset"),
        dependencies: Vec::new(),
    });
    ImportManifest::new(target.clone()).upsert(valid).unwrap();

    let mut missing_fragment = record(
        "missing-fragment.asset",
        primary_id,
        target.clone(),
        Vec::new(),
    );
    missing_fragment
        .outputs
        .push(output(AssetId::new(), Vec::new()));
    assert!(
        ImportManifest::new(target.clone())
            .upsert(missing_fragment)
            .is_err()
    );

    let mut mismatched_id = record(
        "mismatched-id.asset",
        primary_id,
        target.clone(),
        Vec::new(),
    );
    let mut mismatched_output = output(AssetId::new(), Vec::new());
    mismatched_output.subasset = Some(fragment.to_owned());
    mismatched_id.outputs.push(mismatched_output);
    assert!(
        ImportManifest::new(target.clone())
            .upsert(mismatched_id)
            .is_err()
    );

    let mut noncanonical = record("noncanonical.asset", primary_id, target.clone(), Vec::new());
    noncanonical.outputs.push(ManifestOutput {
        asset_id: AssetId::subasset(primary_id, fragment),
        subasset: Some("sprite//idle".to_owned()),
        type_name: "TestAsset".to_owned(),
        object_sha256: hash_bytes(b"noncanonical subasset"),
        dependencies: Vec::new(),
    });
    assert!(ImportManifest::new(target).upsert(noncanonical).is_err());
}

#[test]
fn output_and_reverse_dependency_queries_are_manifest_scoped() {
    let target = ImportTarget::default();
    let dependency = AssetId::new();
    let dependent = AssetId::new();
    let source_key = AssetKey::project("dependent.asset").unwrap();
    let mut manifest = ImportManifest::new(target.clone());
    manifest
        .upsert(record(
            "dependent.asset",
            dependent,
            target,
            vec![dependency],
        ))
        .unwrap();

    assert_eq!(manifest.dependencies_of(dependent), vec![dependency]);
    assert_eq!(manifest.dependents_of(dependency), vec![dependent]);
    assert_eq!(manifest.dependent_sources_of(dependency), vec![source_key]);
}

#[test]
fn duplicate_output_ownership_is_rejected_but_objects_may_be_shared() {
    let target = ImportTarget::default();
    let shared_id = AssetId::new();
    let first = record("first.asset", shared_id, target.clone(), Vec::new());
    let mut duplicate = record("second.asset", shared_id, target.clone(), Vec::new());
    duplicate.outputs[0].object_sha256 = first.outputs[0].object_sha256.clone();
    let mut manifest = ImportManifest::new(target.clone());
    manifest.insert_new(first).unwrap();
    assert!(matches!(
        manifest.insert_new(duplicate),
        Err(AssetRegistryError::Duplicate(_))
    ));

    let mut shared_object = record("third.asset", AssetId::new(), target, Vec::new());
    shared_object.outputs[0].object_sha256 = manifest.all_records().next().unwrap().outputs[0]
        .object_sha256
        .clone();
    manifest.upsert(shared_object).unwrap();
}

#[test]
fn a_moved_source_supersedes_its_record_at_the_old_path() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let mut manifest = ImportManifest::new(target.clone());
    let before = record("before.asset", id, target.clone(), Vec::new());
    manifest.upsert(before.clone()).unwrap();

    let after = record("after.asset", id, target, Vec::new());
    let previous = manifest.upsert(after.clone()).unwrap();

    assert_eq!(previous, Some(before));
    let kept: Vec<_> = manifest.all_records().collect();
    assert_eq!(kept, vec![&after]);
    assert_eq!(manifest.output(id).map(|output| output.asset_id), Some(id));
}

#[test]
fn output_dependencies_must_be_declared_by_the_action_or_emitted_locally() {
    let target = ImportTarget::default();
    let source = AssetId::new();
    let undeclared = AssetId::new();
    let invalid = ImportRecord {
        action: action("invalid.asset", source, target.clone(), Vec::new()),
        outputs: vec![output(source, vec![undeclared])],
    };
    assert!(ImportManifest::new(target).upsert(invalid).is_err());
}

#[test]
fn output_cannot_depend_on_itself() {
    let target = ImportTarget::default();
    let source = AssetId::new();
    let mut invalid = record("invalid.asset", source, target.clone(), Vec::new());
    invalid.outputs[0].dependencies = vec![source];

    assert!(ImportManifest::new(target).upsert(invalid).is_err());
}

#[test]
fn duplicate_outputs_inside_one_record_are_rejected() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let mut duplicate = record("asset.test", id, target.clone(), Vec::new());
    duplicate.outputs.push(output(id, Vec::new()));
    assert!(matches!(
        ImportManifest::new(target).upsert(duplicate),
        Err(AssetRegistryError::Duplicate(_))
    ));
}

#[test]
fn remove_source_uses_the_exact_primary_asset_key() {
    let target = ImportTarget::default();
    let id = AssetId::new();
    let source_key = AssetKey::project("asset.test").unwrap();
    let mut manifest = ImportManifest::new(target.clone());
    manifest
        .upsert(record("asset.test", id, target, Vec::new()))
        .unwrap();

    let removed = manifest.remove_source(&source_key).unwrap();
    assert_eq!(removed.outputs[0].asset_id, id);
    assert!(manifest.is_empty());
}

#[test]
fn serialization_is_deterministic_by_primary_asset_key() {
    let target = ImportTarget::default();
    let first_id = AssetId::new();
    let second_id = AssetId::new();
    let first_record = record("a.asset", first_id, target.clone(), Vec::new());
    let second_record = record("b.asset", second_id, target.clone(), Vec::new());
    let mut first = ImportManifest::new(target.clone());
    first.upsert(second_record.clone()).unwrap();
    first.upsert(first_record.clone()).unwrap();
    let mut second = ImportManifest::new(target);
    second.upsert(first_record).unwrap();
    second.upsert(second_record).unwrap();

    assert_eq!(first.to_toml().unwrap(), second.to_toml().unwrap());
}

#[test]
fn malformed_current_manifest_and_unknown_schema_are_rejected() {
    let serialized = ImportManifest::new(ImportTarget::default())
        .to_toml()
        .unwrap();
    let with_unknown = serialized.replace(
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}"),
        &format!("schema = {IMPORT_MANIFEST_SCHEMA}\nunknown = true"),
    );
    assert!(ImportManifest::from_toml(&with_unknown).is_err());
    let error = ImportManifest::from_toml(&format!("schema = {}", u32::MAX))
        .expect_err("only import manifest schema 1 is supported");
    assert!(matches!(
        error,
        AssetRegistryError::UnsupportedSchema {
            version: u32::MAX,
            expected: IMPORT_MANIFEST_SCHEMA,
            ..
        }
    ));
    assert_eq!(
        error.to_string(),
        format!(
            "import manifest: unsupported version {}; expected 1",
            u32::MAX
        )
    );
}
