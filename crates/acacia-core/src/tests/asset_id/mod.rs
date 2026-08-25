use super::*;

#[test]
fn asset_id_new_is_unique() {
    let a = AssetId::new();
    let b = AssetId::new();
    assert_ne!(a, b);
}

#[test]
fn from_stable_name_matches_managed_derivation() {
    // Golden value computed from the managed `AssetId.FromStableName`
    // (SHA-256 of the UTF-8 name, first 16 bytes, version 5, RFC 4122
    // variant, big-endian Guid). Keeps Rust and C# byte-for-byte in sync
    // so staged project settings cache under the id `ProjectSettings.Get`
    // looks up.
    let id = AssetId::from_stable_name("settings://render_pipeline");
    assert_eq!(id.to_string(), "e074619e-c74a-5464-843c-2ca8cc3ffde2");
}

#[test]
fn from_stable_name_is_deterministic_and_distinct() {
    let a = AssetId::from_stable_name("settings://render_pipeline");
    let b = AssetId::from_stable_name("settings://render_pipeline");
    let c = AssetId::from_stable_name("settings://physics");
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn asset_id_nil_is_distinct_from_new() {
    let id = AssetId::new();
    assert_ne!(AssetId::NIL, id);
}

#[test]
fn asset_id_nil_sentinel() {
    assert_eq!(AssetId::NIL.uuid(), Uuid::nil());
}

#[test]
fn asset_id_display_fromstr_round_trip() {
    let original = AssetId::new();
    let s = original.to_string();
    let parsed: AssetId = s.parse().expect("round-trip parse failed");
    assert_eq!(original, parsed);
}

#[test]
fn asset_id_serde_toml_round_trip() {
    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Wrapper {
        id: AssetId,
    }

    let original = Wrapper { id: AssetId::new() };
    let serialized = toml::to_string(&original).expect("serialization failed");
    let deserialized: Wrapper = toml::from_str(&serialized).expect("deserialization failed");
    assert_eq!(original, deserialized);
}

#[test]
fn asset_id_from_uuid() {
    let uuid = Uuid::from_u128(0x1234_5678_9ABC_DEF0_1234_5678_9ABC_DEF0);
    let id = AssetId::from_uuid(uuid);
    assert_eq!(id.uuid(), uuid);
}

#[test]
fn asset_id_subasset_is_deterministic() {
    let parent = AssetId::new();
    // Same inputs always derive the same id.
    assert_eq!(
        AssetId::subasset(parent, "lod/0"),
        AssetId::subasset(parent, "lod/0")
    );
}

#[test]
fn asset_id_subasset_varies_by_fragment_and_parent() {
    let parent = AssetId::new();
    // Different fragments under the same parent are distinct.
    assert_ne!(
        AssetId::subasset(parent, "lod/0"),
        AssetId::subasset(parent, "lod/1")
    );
    // The same fragment under different parents is distinct.
    let other = AssetId::new();
    assert_ne!(
        AssetId::subasset(parent, "lod/0"),
        AssetId::subasset(other, "lod/0")
    );
    // And a derived subasset is never its parent.
    assert_ne!(AssetId::subasset(parent, "lod/0"), parent);
}

#[test]
fn asset_id_fromstr_invalid() {
    let result = "not-a-valid-uuid".parse::<AssetId>();
    assert!(result.is_err());
}

#[test]
fn asset_type_id_same_type_same_id() {
    struct Foo;
    let a = AssetTypeId::of::<Foo>();
    let b = AssetTypeId::of::<Foo>();
    assert_eq!(a, b);
}

#[test]
fn asset_type_id_different_types_different_ids() {
    struct Bar;
    struct Baz;
    let a = AssetTypeId::of::<Bar>();
    let b = AssetTypeId::of::<Baz>();
    assert_ne!(a, b);
}

#[test]
fn asset_id_copy_semantics() {
    let original = AssetId::new();
    let copy = original;
    assert_eq!(original, copy);
}

#[test]
fn asset_id_debug_short_form() {
    let id = AssetId::new();
    let debug = format!("{:?}", id);
    let display = format!("{}", id);
    assert!(debug.len() < display.len());
    let inner_hex = id.uuid().simple().to_string();
    assert!(debug.contains(&inner_hex[..8]));
}

#[test]
fn asset_id_nil_display_fromstr_round_trip() {
    let s = AssetId::NIL.to_string();
    let parsed: AssetId = s.parse().expect("nil round-trip parse failed");
    assert_eq!(AssetId::NIL, parsed);
}

#[test]
fn asset_type_id_ordering() {
    struct Alpha;
    struct Beta;
    let a = AssetTypeId::of::<Alpha>();
    let b = AssetTypeId::of::<Beta>();
    assert!(a != b);
    assert!(a < b || b < a);
}

#[test]
fn asset_ref_nil_is_nil() {
    struct Dummy;
    impl Resource for Dummy {}
    impl Asset for Dummy {
        const TYPE_NAME: &'static str = "Dummy";
    }

    let r = AssetRef::<Dummy>::nil();
    assert!(r.is_nil());
    assert_eq!(r.id(), AssetId::NIL);
}

#[test]
fn asset_ref_from_uuid_round_trip() {
    struct Dummy;
    impl Resource for Dummy {}
    impl Asset for Dummy {
        const TYPE_NAME: &'static str = "Dummy";
    }

    let uuid = Uuid::from_u128(0x1234_5678_9ABC_DEF0_1234_5678_9ABC_DEF0);
    let r = AssetRef::<Dummy>::from_uuid(uuid);
    assert_eq!(r.uuid(), uuid);
    assert!(!r.is_nil());
}

#[test]
fn asset_ref_to_from_bytes() {
    struct Dummy;
    impl Resource for Dummy {}
    impl Asset for Dummy {
        const TYPE_NAME: &'static str = "Dummy";
    }

    let original = AssetRef::<Dummy>::new(AssetId::new());
    let bytes = original.to_bytes();
    let recovered = AssetRef::<Dummy>::from_bytes(bytes);
    assert_eq!(original, recovered);
}

#[test]
fn asset_ref_copy_clone() {
    struct Dummy;
    impl Resource for Dummy {}
    impl Asset for Dummy {
        const TYPE_NAME: &'static str = "Dummy";
    }

    let a = AssetRef::<Dummy>::new(AssetId::new());
    let b = a;
    assert_eq!(a, b);
}

#[test]
fn asset_ref_default_is_nil() {
    struct Dummy;
    impl Resource for Dummy {}
    impl Asset for Dummy {
        const TYPE_NAME: &'static str = "Dummy";
    }

    let r = AssetRef::<Dummy>::default();
    assert!(r.is_nil());
}

#[test]
fn asset_id_default_is_random() {
    // Default delegates to AssetId::new(), so two defaults are distinct.
    assert_ne!(AssetId::default(), AssetId::default());
}

#[test]
fn asset_id_is_send_sync() {
    // Compile-time guarantee, enforced as a test (was a `const _` block).
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<AssetId>();
}

#[test]
#[allow(clippy::clone_on_copy)]
fn asset_ref_clone_debug_hash() {
    struct Dummy;
    impl Resource for Dummy {}

    let r = AssetRef::<Dummy>::new(AssetId::new());

    let cloned = r.clone();
    assert_eq!(r, cloned);

    let dbg = format!("{:?}", r);
    assert!(dbg.contains("AssetRef"));

    let mut set = std::collections::HashSet::new();
    set.insert(r);
    assert!(set.contains(&cloned));
}
