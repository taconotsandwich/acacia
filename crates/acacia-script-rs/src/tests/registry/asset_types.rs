use super::*;

const OWNER: &str = "test_game::Mover";
const FIELD: &str = "target";

fn field_meta(kind: FieldKind, asset_type: Option<&[u8]>) -> FieldMeta {
    let (asset_type_ptr, asset_type_len) = asset_type
        .map(|name| (name.as_ptr(), name.len()))
        .unwrap_or((core::ptr::null(), 0));
    FieldMeta {
        name_ptr: FIELD.as_ptr(),
        name_len: FIELD.len(),
        asset_type_ptr,
        asset_type_len,
        kind: kind as u32,
        flags: 0,
    }
}

fn register_field(field: &FieldMeta) -> Result<NativeScriptRegistry, RegistryError> {
    let record = ScriptRecord {
        fields: field,
        field_count: 1,
        ..bare_record(OWNER)
    };
    register_one(&record)
}

fn rejected_field(field: &FieldMeta) -> RegistryError {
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
fn non_asset_field_with_asset_type_span_is_rejected() {
    let field = field_meta(FieldKind::String, Some(b"acacia.image.texture"));
    let error = rejected_field(&field);

    assert_malformed(&error, "kind String but carries an asset type span");
}

#[test]
fn asset_ref_field_without_asset_type_span_is_rejected() {
    let field = field_meta(FieldKind::AssetRef, None);
    let error = rejected_field(&field);

    assert_malformed(&error, "AssetRef but its asset type span is null");
}

#[test]
fn asset_type_must_be_nonempty_valid_utf8() {
    for (bytes, detail) in [
        (&b""[..], "empty asset type"),
        (&b"acacia.\xfftexture"[..], "not valid UTF-8"),
    ] {
        let field = field_meta(FieldKind::AssetRef, Some(bytes));
        let error = rejected_field(&field);
        assert_malformed(&error, detail);
    }
}

#[test]
fn asset_type_must_match_descriptor_key_lexical_rules() {
    for (bytes, detail) in [
        ("acacia.image.téxture".as_bytes(), "not ASCII"),
        (
            b" acacia.image.texture" as &[u8],
            "leading or trailing ASCII whitespace",
        ),
        (
            b"acacia.image.texture " as &[u8],
            "leading or trailing ASCII whitespace",
        ),
        (b"acacia.image.\x7ftexture" as &[u8], "control character"),
    ] {
        let field = field_meta(FieldKind::AssetRef, Some(bytes));
        let error = rejected_field(&field);
        assert_malformed(&error, detail);
    }
}

#[test]
fn valid_asset_type_survives_registration() {
    const ASSET_TYPE: &str = "acacia.image.texture";
    let field = field_meta(FieldKind::AssetRef, Some(ASSET_TYPE.as_bytes()));
    let registry = register_field(&field).expect("valid asset type must register");
    let entry = registry
        .get(ScriptTypeId::from_name(OWNER))
        .expect("registered owner must be present");

    assert_eq!(entry.fields()[0].asset_type.as_deref(), Some(ASSET_TYPE));
}
