//! Unit tests for [`FieldValue`] and [`field_deserialize_thunk`].
//!
//! Field values are authored as TOML for readability, then encoded to the TLV
//! wire format the runtime actually stages, so these tests exercise the exact
//! `authoring TOML -> binary -> strict read` path the pipeline runs.

use super::*;
use acacia_scripting_core::field_tlv::encode_toml_table;

/// Author fields as TOML and encode them to the TLV payload the runtime stages.
fn tlv(toml_text: &str) -> Vec<u8> {
    let table: toml::Table = toml_text.parse().expect("valid TOML");
    encode_toml_table(&table)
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
fn v1_empty_table_is_ok_and_keeps_all_defaults() {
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

// ---- FieldValue::KIND and to_toml_value ------------------------------------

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

/// Assert `read_authored(to_toml_value(value)) == Some(value)` - the write side
/// is the exact inverse of the read side, so a default serialized here decodes
/// back to the same value at play time.
fn assert_round_trips<V>(value: V)
where
    V: FieldValue + PartialEq + std::fmt::Debug,
{
    let mut table = toml::Table::new();
    table.insert("k".to_owned(), value.to_toml_value());
    let text = toml::to_string(&table).expect("serialize");
    let fields = parse(&text);
    let read = <V as FieldValue>::read_authored(&fields, "k").expect("read");
    assert_eq!(read, Some(value));
}

#[test]
fn scalar_and_vector_to_toml_values_round_trip() {
    assert_round_trips(true);
    assert_round_trips(-9i8);
    assert_round_trips(1234i32);
    assert_round_trips(-5_000_000_000i64);
    assert_round_trips(250u8);
    assert_round_trips(4_000_000_000u32);
    assert_round_trips(1.5f32);
    assert_round_trips(-2.25f64);
    assert_round_trips('z');
    assert_round_trips("hello".to_owned());
    assert_round_trips(Vec2::new(1.0, 2.0));
    assert_round_trips(Vec3::new(1.0, 2.0, 3.0));
    assert_round_trips(Vec4::new(1.0, 2.0, 3.0, 4.0));
    assert_round_trips(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0));
}

#[test]
fn a_u64_beyond_i64_survives_as_a_string() {
    // TOML integers are i64; a value past i64::MAX must serialize as a decimal
    // string and read back to the same u64 (never silently truncate).
    let big = u64::MAX;
    assert!(u64::try_from(i64::MAX).is_ok());
    let mut table = toml::Table::new();
    table.insert("k".to_owned(), big.to_toml_value());
    // It really is stored as a string, not a (would-overflow) integer.
    assert!(matches!(table["k"], toml::Value::String(_)));
    let text = toml::to_string(&table).unwrap();
    let fields = parse(&text);
    assert_eq!(
        <u64 as FieldValue>::read_authored(&fields, "k").unwrap(),
        Some(big)
    );
}

// ---- Reference fields: NodeRef and AssetRef --------------------------------

/// A stand-in asset type for the `AssetRef<T>` field tests.
struct TestAsset;
impl acacia_core::Resource for TestAsset {}

#[test]
fn node_ref_reads_an_authored_uuid_and_round_trips() {
    let id = Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788);
    let mut table = toml::Table::new();
    table.insert("k".to_owned(), NodeRef::from_uuid(id).to_toml_value());
    let text = toml::to_string(&table).unwrap();
    let fields = parse(&text);
    let read = <NodeRef as FieldValue>::read_authored(&fields, "k")
        .unwrap()
        .unwrap();
    assert_eq!(read.uuid(), id);
    assert!(!read.is_unset());
}

#[test]
fn an_unset_node_ref_writes_empty_and_reads_back_unset() {
    // The default (unset) NodeRef serializes to the empty string, which reads
    // back as the nil (unset) reference - an explicit "no target".
    assert_eq!(
        NodeRef::UNSET.to_toml_value(),
        toml::Value::String(String::new())
    );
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
fn asset_ref_reads_an_authored_uuid_and_round_trips() {
    let id = Uuid::from_u128(0xdead_beef_dead_beef_dead_beef_dead_beef);
    let value = AssetRef::<TestAsset>::from_uuid(id);
    assert_round_trips(value);
    assert_eq!(value.uuid(), id);
}

// ---- DefaultFieldsBuilder --------------------------------------------------

#[test]
fn default_fields_builder_serializes_a_defaults_table() {
    let mut builder = DefaultFieldsBuilder::new();
    builder.field("speed", &2.5f32);
    builder.field("name", &"knob".to_owned());
    builder.field("target", &NodeRef::UNSET);
    let bytes = builder.finish();

    // `DefaultFieldsBuilder` stays TOML (the native manifest consumes it as
    // TOML text), so decode its output as TOML and route it through the same
    // TOML -> TLV bridge the loader uses before strict-reading.
    let text = std::str::from_utf8(bytes).expect("builder emits UTF-8 TOML");
    let fields = parse(text);
    assert_eq!(
        <f32 as FieldValue>::read_authored(&fields, "speed").unwrap(),
        Some(2.5)
    );
    assert_eq!(
        <String as FieldValue>::read_authored(&fields, "name").unwrap(),
        Some("knob".to_owned())
    );
    assert!(<NodeRef as FieldValue>::read_authored(&fields, "target")
        .unwrap()
        .unwrap()
        .is_unset());
}

#[test]
fn an_empty_default_fields_builder_yields_the_empty_slice() {
    let bytes = DefaultFieldsBuilder::new().finish();
    assert!(bytes.is_empty());
    let table = std::str::from_utf8(bytes)
        .expect("builder emits UTF-8 TOML")
        .parse::<toml::Table>()
        .expect("empty TOML table");
    let payload = encode_toml_table(&table);
    assert!(AuthoredScriptFields::parse(&payload).unwrap().is_empty());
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
//        = note: collection fields are not yet supported as `#[field]`
//
// The message body comes from the `#[diagnostic::on_unimplemented]` on
// `FieldValue`. (Asserted here as documentation rather than via `trybuild`, to
// avoid a heavy compile-fail harness in this crate.)
