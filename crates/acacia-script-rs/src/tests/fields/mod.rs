//! Unit tests for [`FieldValue`] and [`field_deserialize_thunk`].
//!
//! Field values are authored as TOML for readability, then encoded to the TLV
//! wire format the runtime actually stages, so these tests exercise the exact
//! `authoring TOML -> binary -> strict read` path the pipeline runs.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::{format, vec};

use super::*;
use acacia_scripting_core::field_tlv::{encode_value_table, AuthoredValue};

/// Author fields as TOML and encode them to the TLV payload the runtime stages.
fn tlv(toml_text: &str) -> Vec<u8> {
    let table: acacia_binary::Table = toml::from_str(toml_text).expect("valid TOML");
    encode_value_table(&table)
}

fn parse(toml_text: &str) -> AuthoredScriptFields {
    AuthoredScriptFields::parse(&tlv(toml_text)).expect("valid TLV")
}

#[test]
fn field_value_impls_delegate_to_strict_readers() {
    let f = parse("s = 2.5\ni = -7\nb = true\nt = \"hi\"\nv = [1.0, 2.0, 3.0]\n");
    assert_eq!(
        <f32 as FieldValue>::read_authored(&f, "s").unwrap(),
        Some(2.5)
    );
    assert_eq!(
        <i32 as FieldValue>::read_authored(&f, "i").unwrap(),
        Some(-7)
    );
    assert_eq!(
        <bool as FieldValue>::read_authored(&f, "b").unwrap(),
        Some(true)
    );
    assert_eq!(
        <String as FieldValue>::read_authored(&f, "t").unwrap(),
        Some("hi".to_owned())
    );
    assert_eq!(
        <Vec3 as FieldValue>::read_authored(&f, "v").unwrap(),
        Some(Vec3::new(1.0, 2.0, 3.0))
    );
    // Absent -> None (keep default); wrong-typed -> Err.
    assert_eq!(
        <f32 as FieldValue>::read_authored(&f, "absent").unwrap(),
        None
    );
    assert!(<i32 as FieldValue>::read_authored(&f, "t").is_err());
}

/// A stand-in for a derived script: `speed`/`name`/`count` are `#[field]`s;
/// `transient` is not and must never be touched by deserialization.
#[derive(Default, PartialEq, Debug)]
struct Demo {
    speed: f32,
    name: String,
    count: i32,
    transient: bool,
}

impl DeserializeFields for Demo {
    fn acacia_deserialize_fields(
        &mut self,
        fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        if let Some(v) = <f32 as FieldValue>::read_authored(fields, "speed")? {
            self.speed = v;
        }
        if let Some(v) = <String as FieldValue>::read_authored(fields, "name")? {
            self.name = v;
        }
        if let Some(v) = <i32 as FieldValue>::read_authored(fields, "count")? {
            self.count = v;
        }
        Ok(())
    }
}

/// Run the thunk over `Demo` and return `(status, instance)`.
fn run_thunk(payload: &[u8]) -> (DeserializeStatus, Demo) {
    let mut demo = Demo::default();
    // SAFETY: `demo` is a live, initialized `Demo`; `payload` is valid for its
    // length; the pointer is not aliased for the duration of the call.
    let status = unsafe {
        field_deserialize_thunk::<Demo>(
            (&mut demo as *mut Demo).cast(),
            payload.as_ptr(),
            payload.len(),
        )
    };
    (status, demo)
}

#[test]
fn thunk_applies_authored_fields_and_leaves_transient_default() {
    let (status, demo) = run_thunk(&tlv("speed = 4.5\nname = \"knob\"\ncount = 9\n"));
    assert!(status.is_ok());
    assert_eq!(
        demo,
        Demo {
            speed: 4.5,
            name: "knob".to_owned(),
            count: 9,
            transient: false, // never authored, never touched
        }
    );
}

#[test]
fn thunk_keeps_defaults_for_unauthored_fields() {
    // Only `count` is authored; the others keep their Default.
    let (status, demo) = run_thunk(&tlv("count = 3\n"));
    assert!(status.is_ok());
    assert_eq!(demo.speed, 0.0);
    assert_eq!(demo.name, "");
    assert_eq!(demo.count, 3);
}

#[test]
fn empty_binary_table_is_ok_and_keeps_all_defaults() {
    let (status, demo) = run_thunk(&tlv(""));
    assert!(status.is_ok());
    assert_eq!(demo, Demo::default());
}

#[test]
fn zero_byte_payload_is_rejected() {
    let (status, demo) = run_thunk(b"");
    assert_eq!(status, DeserializeStatus::INVALID_PAYLOAD);
    assert_eq!(demo, Demo::default());
}

#[test]
fn null_payload_is_rejected() {
    let mut demo = Demo::default();
    // SAFETY: a zero-length payload; the thunk never dereferences the null ptr.
    let status = unsafe {
        field_deserialize_thunk::<Demo>((&mut demo as *mut Demo).cast(), core::ptr::null(), 0)
    };
    assert_eq!(status, DeserializeStatus::INVALID_PAYLOAD);
    assert_eq!(demo, Demo::default());
}

#[test]
fn invalid_payload_reports_invalid_payload_status() {
    let (status, demo) = run_thunk(&[0xff, 0xfe, 0x00]);
    assert_eq!(status, DeserializeStatus::INVALID_PAYLOAD);
    // Nothing was applied.
    assert_eq!(demo, Demo::default());
}

#[test]
fn wrong_typed_field_reports_field_type_mismatch() {
    // `count` must be an integer; a string is a hard mismatch.
    let (status, demo) = run_thunk(&tlv("speed = 1.0\ncount = \"nope\"\n"));
    assert_eq!(status, DeserializeStatus::FIELD_TYPE_MISMATCH);
    // `speed` was applied before `count` failed; the instance is partially
    // applied, which is why the router must drop (never attach) it.
    assert_eq!(demo.speed, 1.0);
}

// ---- FieldValue::KIND ------------------------------------------------------

#[test]
fn field_kinds_match_their_types() {
    assert_eq!(<bool as FieldValue>::KIND, FieldKind::Bool);
    assert_eq!(<i8 as FieldValue>::KIND, FieldKind::I8);
    assert_eq!(<i32 as FieldValue>::KIND, FieldKind::I32);
    assert_eq!(<u64 as FieldValue>::KIND, FieldKind::U64);
    assert_eq!(<f32 as FieldValue>::KIND, FieldKind::F32);
    assert_eq!(<char as FieldValue>::KIND, FieldKind::Char);
    assert_eq!(<String as FieldValue>::KIND, FieldKind::String);
    assert_eq!(<Vec3 as FieldValue>::KIND, FieldKind::Vec3);
    assert_eq!(<Quat as FieldValue>::KIND, FieldKind::Quat);
    assert_eq!(<NodeRef as FieldValue>::KIND, FieldKind::NodeRef);
    assert_eq!(
        <AssetRef<TestAsset> as FieldValue>::KIND,
        FieldKind::AssetRef
    );
}

#[test]
fn a_u64_beyond_i64_reads_from_its_canonical_decimal_string() {
    let big = u64::MAX;
    let payload = acacia_scripting_core::field_tlv::encode_fields(&[(
        "k".to_owned(),
        AuthoredValue::Str(big.to_string()),
    )]);
    let fields = AuthoredScriptFields::parse(&payload).expect("valid binary fields");
    assert_eq!(
        <u64 as FieldValue>::read_authored(&fields, "k").unwrap(),
        Some(big)
    );
}

// ---- Reference fields: NodeRef and AssetRef --------------------------------

/// A stand-in asset type for the `AssetRef<T>` field tests.
struct TestAsset;
impl acacia_core::Resource for TestAsset {}
impl acacia_core::Asset for TestAsset {
    const TYPE_NAME: &'static str = "test.asset";
}

#[test]
fn asset_reference_field_values_carry_the_target_catalog_type() {
    assert_eq!(
        <AssetRef<TestAsset> as FieldValue>::ASSET_TYPE,
        Some(TestAsset::TYPE_NAME)
    );
    assert_eq!(
        <Vec<AssetRef<TestAsset>> as FieldValue>::ASSET_TYPE,
        Some(TestAsset::TYPE_NAME)
    );
    assert_eq!(<u32 as FieldValue>::ASSET_TYPE, None);
}

#[test]
fn node_ref_reads_an_authored_uuid() {
    let id = Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788);
    let payload = acacia_scripting_core::field_tlv::encode_fields(&[(
        "k".to_owned(),
        AuthoredValue::Str(id.to_string()),
    )]);
    let fields = AuthoredScriptFields::parse(&payload).expect("valid binary fields");
    let read = <NodeRef as FieldValue>::read_authored(&fields, "k")
        .unwrap()
        .unwrap();
    assert_eq!(read.uuid(), id);
    assert!(!read.is_unset());
}

#[test]
fn an_empty_node_ref_reads_as_explicitly_unset() {
    let fields = parse("k = \"\"\n");
    let read = <NodeRef as FieldValue>::read_authored(&fields, "k")
        .unwrap()
        .unwrap();
    assert!(read.is_unset());
}

#[test]
fn an_absent_reference_is_none_not_unset() {
    // Absent -> None (keep the member's Default); an empty string -> an explicit
    // unset. The two are deliberately distinct.
    let fields = parse("other = 1\n");
    assert_eq!(
        <NodeRef as FieldValue>::read_authored(&fields, "k").unwrap(),
        None
    );
    assert_eq!(
        <AssetRef<TestAsset> as FieldValue>::read_authored(&fields, "k").unwrap(),
        None
    );
}

#[test]
fn a_malformed_reference_uuid_is_a_type_mismatch() {
    let fields = parse("k = \"not-a-uuid\"\n");
    let err = <NodeRef as FieldValue>::read_authored(&fields, "k").unwrap_err();
    assert!(matches!(
        err,
        AuthoredFieldError::TypeMismatch { expected, .. } if expected == "NodeRef"
    ));
}

#[test]
fn a_reference_tolerates_ascii_padding_only() {
    let uuid = "0b7ff2b4-3d2f-4c62-9e3a-6f5f2c1a9d84";
    let fields = parse(&format!("k = \" {uuid} \"\n"));
    let read = <NodeRef as FieldValue>::read_authored(&fields, "k")
        .unwrap()
        .unwrap();
    assert_eq!(read.uuid().to_string(), uuid);

    // A no-break space rides into `Uuid::parse_str`, which rejects it - the
    // same answer the host's `check_ref_uuid` gives at registration.
    let fields = parse(&format!("k = \"\u{a0}{uuid}\"\n"));
    let err = <NodeRef as FieldValue>::read_authored(&fields, "k").unwrap_err();
    assert!(matches!(
        err,
        AuthoredFieldError::TypeMismatch { expected, .. } if expected == "NodeRef"
    ));
}

#[test]
fn asset_ref_reads_an_authored_uuid() {
    let id = Uuid::from_u128(0xdead_beef_dead_beef_dead_beef_dead_beef);
    let payload = acacia_scripting_core::field_tlv::encode_fields(&[(
        "k".to_owned(),
        AuthoredValue::Str(id.to_string()),
    )]);
    let fields = AuthoredScriptFields::parse(&payload).expect("valid binary fields");
    let value = <AssetRef<TestAsset> as FieldValue>::read_authored(&fields, "k")
        .unwrap()
        .unwrap();
    assert_eq!(value.uuid(), id);
}

// ---- Vec<T> fields ---------------------------------------------------------

#[test]
fn a_vec_field_carries_its_element_kind_and_the_list_arity() {
    // The kind axis and the arity axis are independent: `Vec<T>` reports `T`'s
    // kind, and only `IS_LIST` distinguishes it from a bare `T`. `IS_LIST` is a
    // const, so assert it as one - the derive reads it in const position too.
    const {
        assert!(<Vec<f32> as FieldValue>::IS_LIST);
        assert!(!<f32 as FieldValue>::IS_LIST);
        assert!(<Vec<AssetRef<TestAsset>> as FieldValue>::IS_LIST);
    }

    assert_eq!(<Vec<f32> as FieldValue>::KIND, FieldKind::F32);
    assert_eq!(<Vec<String> as FieldValue>::KIND, FieldKind::String);
    assert_eq!(<Vec<Vec3> as FieldValue>::KIND, FieldKind::Vec3);
    assert_eq!(<Vec<Quat> as FieldValue>::KIND, FieldKind::Quat);
    assert_eq!(<Vec<bool> as FieldValue>::KIND, FieldKind::Bool);
    assert_eq!(<Vec<u64> as FieldValue>::KIND, FieldKind::U64);
    assert_eq!(<Vec<char> as FieldValue>::KIND, FieldKind::Char);
    assert_eq!(<Vec<NodeRef> as FieldValue>::KIND, FieldKind::NodeRef);
    assert_eq!(
        <Vec<AssetRef<TestAsset>> as FieldValue>::KIND,
        FieldKind::AssetRef
    );
}

#[test]
fn vec_fields_read_every_supported_element_kind() {
    let f = parse(concat!(
        "flags = [true, false]\n",
        "counts = [1, 2, 3]\n",
        "weights = [1.5, 2, -0.25]\n",
        "names = [\"a\", \"bb\"]\n",
        "initials = [\"x\", \"y\"]\n",
        "points = [[1.0, 2.0], [3.0, 4.0]]\n",
        "waypoints = [[1.0, 2.0, 3.0]]\n",
        "spins = [[0.0, 0.0, 0.0, 1.0]]\n",
    ));
    assert_eq!(
        <Vec<bool> as FieldValue>::read_authored(&f, "flags").unwrap(),
        Some(vec![true, false])
    );
    assert_eq!(
        <Vec<i32> as FieldValue>::read_authored(&f, "counts").unwrap(),
        Some(vec![1, 2, 3])
    );
    assert_eq!(
        <Vec<f32> as FieldValue>::read_authored(&f, "weights").unwrap(),
        Some(vec![1.5, 2.0, -0.25])
    );
    assert_eq!(
        <Vec<String> as FieldValue>::read_authored(&f, "names").unwrap(),
        Some(vec!["a".to_owned(), "bb".to_owned()])
    );
    assert_eq!(
        <Vec<char> as FieldValue>::read_authored(&f, "initials").unwrap(),
        Some(vec!['x', 'y'])
    );
    assert_eq!(
        <Vec<Vec2> as FieldValue>::read_authored(&f, "points").unwrap(),
        Some(vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 4.0)])
    );
    assert_eq!(
        <Vec<Vec3> as FieldValue>::read_authored(&f, "waypoints").unwrap(),
        Some(vec![Vec3::new(1.0, 2.0, 3.0)])
    );
    assert_eq!(
        <Vec<Quat> as FieldValue>::read_authored(&f, "spins").unwrap(),
        Some(vec![Quat::IDENTITY])
    );
}

#[test]
fn an_empty_vec_field_is_authored_and_an_absent_one_is_not() {
    // The two are distinct on purpose: an authored `[]` clears the member, while
    // an absent field leaves the script type's own `Default` in place.
    let f = parse("empty = []\n");
    assert_eq!(
        <Vec<String> as FieldValue>::read_authored(&f, "empty").unwrap(),
        Some(Vec::new())
    );
    assert_eq!(
        <Vec<String> as FieldValue>::read_authored(&f, "absent").unwrap(),
        None
    );
}

#[test]
fn a_bad_vec_element_is_reported_against_its_index() {
    let f = parse("weights = [1.0, \"nope\"]\n");
    let err = <Vec<f32> as FieldValue>::read_authored(&f, "weights").unwrap_err();
    assert!(matches!(
        err,
        AuthoredFieldError::TypeMismatch { ref field, expected, .. }
            if field == "weights[1]" && expected == "f32"
    ));

    // A scalar authored where a list belongs names the list type, not the
    // element type, so the message points at the real mistake.
    let g = parse("weights = 1.0\n");
    let err = <Vec<f32> as FieldValue>::read_authored(&g, "weights").unwrap_err();
    assert!(matches!(
        err,
        AuthoredFieldError::TypeMismatch { expected, .. } if expected == "Vec<f32>"
    ));
}

#[test]
fn reference_lists_read_and_report_like_their_scalars() {
    let a = Uuid::from_u128(0x1111_2222_3333_4444_5555_6666_7777_8888);
    let b = Uuid::from_u128(0xaaaa_bbbb_cccc_dddd_eeee_ffff_0000_1111);
    let payload = acacia_scripting_core::field_tlv::encode_fields(&[
        (
            "nodes".to_owned(),
            AuthoredValue::Array(vec![
                AuthoredValue::Str(a.to_string()),
                // An empty entry is the same explicit "unset" it is for a scalar.
                AuthoredValue::Str(String::new()),
            ]),
        ),
        (
            "assets".to_owned(),
            AuthoredValue::Array(vec![AuthoredValue::Str(b.to_string())]),
        ),
        (
            "broken".to_owned(),
            AuthoredValue::Array(vec![AuthoredValue::Str("not-a-uuid".to_owned())]),
        ),
    ]);
    let f = AuthoredScriptFields::parse(&payload).expect("valid binary fields");

    let nodes = <Vec<NodeRef> as FieldValue>::read_authored(&f, "nodes")
        .unwrap()
        .unwrap();
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0].uuid(), a);
    assert!(nodes[1].is_unset());

    let assets = <Vec<AssetRef<TestAsset>> as FieldValue>::read_authored(&f, "assets")
        .unwrap()
        .unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].uuid(), b);

    let err = <Vec<NodeRef> as FieldValue>::read_authored(&f, "broken").unwrap_err();
    assert!(matches!(
        err,
        AuthoredFieldError::TypeMismatch { ref field, expected, .. }
            if field == "broken[0]" && expected == "NodeRef"
    ));
}

/// A script-shaped holder of list fields, run through the real thunk so the
/// whole path - payload parse, per-field read, assignment - is exercised for
/// collections and not just the readers.
#[derive(Default, PartialEq, Debug)]
struct ListDemo {
    weights: Vec<f32>,
    names: Vec<String>,
}

impl DeserializeFields for ListDemo {
    fn acacia_deserialize_fields(
        &mut self,
        fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        if let Some(v) = <Vec<f32> as FieldValue>::read_authored(fields, "weights")? {
            self.weights = v;
        }
        if let Some(v) = <Vec<String> as FieldValue>::read_authored(fields, "names")? {
            self.names = v;
        }
        Ok(())
    }
}

#[test]
fn the_thunk_applies_list_fields() {
    let payload = tlv("weights = [1.0, 2.5]\nnames = [\"a\"]\n");
    let mut demo = ListDemo {
        weights: vec![9.0],
        names: vec!["stale".to_owned()],
    };
    // SAFETY: `demo` is a live, initialized `ListDemo`; the payload is valid for
    // its length and the pointer is not aliased for the call.
    let status = unsafe {
        field_deserialize_thunk::<ListDemo>(
            (&mut demo as *mut ListDemo).cast(),
            payload.as_ptr(),
            payload.len(),
        )
    };
    assert!(status.is_ok());
    assert_eq!(
        demo,
        ListDemo {
            weights: vec![1.0, 2.5],
            names: vec!["a".to_owned()],
        }
    );

    // An authored empty array overwrites a non-empty default; an absent field
    // does not.
    let payload = tlv("weights = []\n");
    let mut demo = ListDemo {
        weights: vec![9.0],
        names: vec!["kept".to_owned()],
    };
    // SAFETY: as above.
    let status = unsafe {
        field_deserialize_thunk::<ListDemo>(
            (&mut demo as *mut ListDemo).cast(),
            payload.as_ptr(),
            payload.len(),
        )
    };
    assert!(status.is_ok());
    assert!(demo.weights.is_empty());
    assert_eq!(demo.names, ["kept"]);
}

// ---- Unsupported-type compile error (probe) --------------------------------
//
// A `#[field]` of an unsupported type must be a *compile* error, not a runtime
// surprise. There is no `FieldValue` impl for arbitrary types, so the derive's
// generated `<TheType as FieldValue>::read_authored(..)` fails to resolve. With
// a hypothetical unsupported type `Widget`, the error reads:
//
//     error[E0277]: `Widget` is not a supported `#[field]` type
//        = help: the trait `FieldValue` is not implemented for `Widget`
//        = note: supported `#[field]` types are the scalar numbers (i8, i16,
//                i32, i64, u8, u16, u32, u64, f32, f64), bool, char, String, the
//                glam vectors Vec2, Vec3, Vec4 and Quat, and the references
//                NodeRef and AssetRef<T>
//        = note: a `Vec<T>` of any one of those is also supported; no other
//                collection is
//
// A collection of something unsupported fails the same way, one trait down:
// `Vec<T>` is a `FieldValue` only where `T: FieldElement`, and no `Vec<T>` is
// ever a `FieldElement`, so both `Vec<Widget>` and `Vec<Vec<f32>>` read:
//
//     error[E0277]: `Vec<f32>` is not a supported `#[field]` element type
//        = help: the trait `FieldElement` is not implemented for `Vec<f32>`
//        = note: a `Vec<T>` `#[field]` element must be one of the supported
//                scalar or reference `#[field]` types
//        = note: nested collections (a `Vec` of `Vec`) are not supported
//
// The message bodies come from the `#[diagnostic::on_unimplemented]` attributes
// on `FieldValue` and `FieldElement`. (Asserted here as documentation rather
// than via `trybuild`, to avoid a heavy compile-fail harness in this crate.)
