use super::*;

const OWNER: &str = "test_game::Mover";
const FIELD: &str = "target";

fn field_meta(kind: FieldKind, asset_type: Option<&'static str>) -> FieldMeta {
    FieldMeta {
        replication: acacia_scripting_core::ReplicationPolicy::NONE,
        name: FIELD,
        asset_type,
        kind,
        container: FieldContainer::Single,
        attributes: &[],
        former_names: &[],
        children: &[],
        variants: &[],
    }
}

fn register_field(field: FieldMeta) -> Result<NativeScriptRegistry, RegistryError> {
    // The derive emits the metadata as a `'static` array; leaking one here is
    // the same shape with the same lifetime.
    let fields: &'static [FieldMeta] = Vec::leak(vec![field]);
    let record = ScriptRecord {
        fields,
        ..bare_record(OWNER)
    };
    register_one(&record)
}

fn rejected_field(field: FieldMeta) -> RegistryError {
    match register_field(field) {
        Ok(_) => panic!("expected field metadata to be rejected"),
        Err(error) => error,
    }
}

fn assert_malformed(error: &RegistryError, detail: &str) {
    let RegistryError::MalformedManifest { reason } = error else {
        panic!("expected malformed manifest, got {error:?}");
    };
    assert!(reason.contains(OWNER), "{reason}");
    assert!(reason.contains(FIELD), "{reason}");
    assert!(reason.contains(detail), "{reason}");
}

#[test]
fn non_asset_field_carrying_an_asset_type_is_rejected() {
    let field = field_meta(FieldKind::String, Some("acacia.image.texture"));
    let error = rejected_field(field);

    assert_malformed(&error, "kind String but carries an asset type");
}

#[test]
fn asset_ref_field_without_an_asset_type_is_rejected() {
    let field = field_meta(FieldKind::AssetRef, None);
    let error = rejected_field(field);

    assert_malformed(&error, "AssetRef but names no asset type");
}

#[test]
fn asset_type_must_be_nonempty() {
    let field = field_meta(FieldKind::AssetRef, Some(""));
    let error = rejected_field(field);
    assert_malformed(&error, "empty asset type");
}

#[test]
fn asset_type_must_match_descriptor_key_lexical_rules() {
    for (name, detail) in [
        ("acacia.image.téxture", "not ASCII"),
        (
            " acacia.image.texture",
            "leading or trailing ASCII whitespace",
        ),
        (
            "acacia.image.texture ",
            "leading or trailing ASCII whitespace",
        ),
        ("acacia.image.\x7ftexture", "control character"),
    ] {
        let field = field_meta(FieldKind::AssetRef, Some(name));
        let error = rejected_field(field);
        assert_malformed(&error, detail);
    }
}

#[test]
fn valid_asset_type_survives_registration() {
    const ASSET_TYPE: &str = "acacia.image.texture";
    let field = field_meta(FieldKind::AssetRef, Some(ASSET_TYPE));
    let registry = register_field(field).expect("valid asset type must register");
    let entry = registry
        .get(ScriptTypeId::from_name(OWNER))
        .expect("registered owner must be present");

    assert_eq!(entry.fields()[0].asset_type.as_deref(), Some(ASSET_TYPE));
}
