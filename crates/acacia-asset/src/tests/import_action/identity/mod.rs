use super::*;
use crate::{ImportRole, TextureFormatOverride};

fn primary() -> ImportPrimaryInput {
    ImportPrimaryInput::new(
        AssetId::new(),
        AssetKey::project("source.bin").unwrap(),
        hash_bytes(b"primary"),
    )
    .unwrap()
}

fn importer() -> ImporterActionIdentity {
    ImporterActionIdentity::new(
        "image",
        "algorithm-1",
        "default",
        "acacia-import",
        "engine-2026.07",
        ImporterImplementation::BuiltIn,
    )
    .unwrap()
}

fn target() -> ImportTarget {
    ImportTarget::new("linux", "x86_64", ImportRole::Client, TextureFormatOverride::Bc, 4096).unwrap()
}

#[test]
fn action_identity_canonicalizes_complete_inputs() {
    let primary = primary();
    let first_key = AssetKey::project("a.bin").unwrap();
    let second_key = AssetKey::project("z.bin").unwrap();
    let first_dependency = AssetId::new();
    let second_dependency = AssetId::new();
    let identity = ImportActionIdentity::new(
        primary.clone(),
        vec![
            ImportSourceInput::new(second_key.clone(), None, false).unwrap(),
            ImportSourceInput::new(first_key.clone(), Some(hash_bytes(b"a")), true).unwrap(),
        ],
        vec![
            ImportAssetDependency::new(second_dependency, None, vec!["project://assets/z.bin".to_owned()]).unwrap(),
            ImportAssetDependency::new(
                first_dependency,
                Some(hash_bytes(b"object")),
                vec!["project://assets/a.bin#sprite/main".to_owned()],
            )
            .unwrap(),
        ],
        ImporterSettings::empty(),
        target(),
        importer(),
    )
    .unwrap();

    assert_eq!(identity.primary(), &primary);
    assert_eq!(identity.source_inputs()[0].source_key(), &first_key);
    assert_eq!(identity.source_inputs()[1].source_key(), &second_key);
    assert!(identity.source_inputs()[0].is_claimed());
    assert!(
        identity
            .asset_dependencies()
            .windows(2)
            .all(|pair| pair[0].asset_id().value() < pair[1].asset_id().value())
    );
    assert_eq!(
        identity.resolve_asset_reference("project://assets/z.bin"),
        Some(second_dependency)
    );
}

#[test]
fn action_identity_json_and_digest_are_deterministic() {
    let identity = ImportActionIdentity::new(
        primary(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target(),
        importer(),
    )
    .unwrap();
    let encoded = identity.canonical_json();
    let decoded: ImportActionIdentity = serde_json::from_slice(&encoded).unwrap();

    assert_eq!(decoded, identity);
    assert_eq!(decoded.canonical_json(), encoded);
    assert_eq!(decoded.sha256(), identity.sha256());
    assert_ne!(identity.sha256(), hash_bytes(&encoded));
}

#[test]
fn primary_and_additional_inputs_require_fragmentless_project_keys() {
    let asset_id = AssetId::new();
    assert!(matches!(
        ImportPrimaryInput::new(
            asset_id,
            AssetKey::package("example", "source.bin").unwrap(),
            hash_bytes(b"source"),
        ),
        Err(ImportActionIdentityError::PrimarySourceNotProject { .. })
    ));
    assert!(matches!(
        ImportSourceInput::new(
            AssetKey::builtin("source.bin").unwrap(),
            Some(hash_bytes(b"source")),
            false,
        ),
        Err(ImportActionIdentityError::SourceInputNotProject { .. })
    ));
    assert!(matches!(
        ImportSourceInput::new(
            AssetKey::project("source.bin#sprite/main").unwrap(),
            Some(hash_bytes(b"source")),
            false,
        ),
        Err(ImportActionIdentityError::SourceInputHasFragment { .. })
    ));
}

#[test]
fn source_input_deserialization_rejects_non_project_identity() {
    let encoded = serde_json::json!({
        "source_key": "pkg://example/source.bin",
        "content_sha256": hash_bytes(b"source"),
        "claimed": false,
    });

    assert!(serde_json::from_value::<ImportSourceInput>(encoded).is_err());
}

#[test]
fn action_identity_rejects_duplicates_self_dependencies_and_shared_references() {
    let primary = primary();
    let duplicate_key = AssetKey::project("other.bin").unwrap();
    let duplicate_input = ImportSourceInput::new(duplicate_key, None, false).unwrap();
    assert!(matches!(
        ImportActionIdentity::new(
            primary.clone(),
            vec![duplicate_input.clone(), duplicate_input],
            Vec::new(),
            ImporterSettings::empty(),
            target(),
            importer(),
        ),
        Err(ImportActionIdentityError::DuplicateSourceInput { .. })
    ));

    let reference = "project://assets/dependency.bin".to_owned();
    let first = ImportAssetDependency::new(AssetId::new(), None, vec![reference.clone()]).unwrap();
    let second = ImportAssetDependency::new(AssetId::new(), None, vec![reference]).unwrap();
    assert!(matches!(
        ImportActionIdentity::new(
            primary.clone(),
            Vec::new(),
            vec![first, second],
            ImporterSettings::empty(),
            target(),
            importer(),
        ),
        Err(ImportActionIdentityError::DuplicateAssetReference { .. })
    ));

    let self_dependency = ImportAssetDependency::new(primary.asset_id(), None, Vec::new()).unwrap();
    assert!(matches!(
        ImportActionIdentity::new(
            primary,
            Vec::new(),
            vec![self_dependency],
            ImporterSettings::empty(),
            target(),
            importer(),
        ),
        Err(ImportActionIdentityError::SelfDependency { .. })
    ));
}

#[test]
fn satisfies_ignores_only_managed_assembly_digest() {
    let primary = primary();
    let base_target = target();
    let managed = |id: &str, version: &str, variant: &str, pkg: &str, engine: &str, asm: &[u8]| {
        ImporterActionIdentity::new(
            id,
            version,
            variant,
            pkg,
            engine,
            ImporterImplementation::Managed {
                assembly_sha256: hash_bytes(asm),
            },
        )
        .unwrap()
    };
    let build = |primary: ImportPrimaryInput,
                 source_inputs: Vec<ImportSourceInput>,
                 deps: Vec<ImportAssetDependency>,
                 settings: ImporterSettings,
                 target: ImportTarget,
                 importer: ImporterActionIdentity| {
        ImportActionIdentity::new(primary, source_inputs, deps, settings, target, importer).unwrap()
    };

    let base_importer = managed("acme.csv", "1", "1", "acme-pkg", "engine-1", b"asm-a");
    let base = build(
        primary.clone(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        base_target.clone(),
        base_importer.clone(),
    );

    let rebuilt = build(
        primary.clone(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        base_target.clone(),
        managed("acme.csv", "1", "1", "acme-pkg", "engine-1", b"asm-b"),
    );
    assert!(base.satisfies(&rebuilt));
    assert_ne!(base, rebuilt);
    assert_ne!(base.sha256(), rebuilt.sha256());

    let builtin = build(
        primary.clone(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        base_target.clone(),
        ImporterActionIdentity::new(
            "acme.csv",
            "1",
            "1",
            "acme-pkg",
            "engine-1",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    );
    assert!(!base.satisfies(&builtin));
    assert!(!builtin.satisfies(&base));

    let changed_cases = [
        build(
            ImportPrimaryInput::new(primary.asset_id(), primary.source_key().clone(), hash_bytes(b"other")).unwrap(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            base_target.clone(),
            base_importer.clone(),
        ),
        build(
            primary.clone(),
            vec![ImportSourceInput::new(AssetKey::project("extra.bin").unwrap(), None, false).unwrap()],
            Vec::new(),
            ImporterSettings::empty(),
            base_target.clone(),
            base_importer.clone(),
        ),
        build(
            primary.clone(),
            Vec::new(),
            vec![ImportAssetDependency::new(AssetId::new(), None, Vec::new()).unwrap()],
            ImporterSettings::empty(),
            base_target.clone(),
            base_importer.clone(),
        ),
        build(
            primary.clone(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::new([("flag", acacia_binary::Value::Boolean(true))]).unwrap(),
            base_target.clone(),
            base_importer.clone(),
        ),
        build(
            primary.clone(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            ImportTarget::standard("linux", ImportRole::Server).unwrap(),
            base_importer,
        ),
        build(
            primary.clone(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            base_target.clone(),
            managed("acme.other", "1", "1", "acme-pkg", "engine-1", b"asm-a"),
        ),
        build(
            primary.clone(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            base_target.clone(),
            managed("acme.csv", "2", "1", "acme-pkg", "engine-1", b"asm-a"),
        ),
        build(
            primary.clone(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            base_target.clone(),
            managed("acme.csv", "1", "2", "acme-pkg", "engine-1", b"asm-a"),
        ),
        build(
            primary.clone(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            base_target.clone(),
            managed("acme.csv", "1", "1", "other-pkg", "engine-1", b"asm-a"),
        ),
        build(
            primary,
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            base_target,
            managed("acme.csv", "1", "1", "acme-pkg", "engine-2", b"asm-a"),
        ),
    ];
    for changed in changed_cases {
        assert!(!base.satisfies(&changed), "must invalidate on {changed:?}");
    }
}
