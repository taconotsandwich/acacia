//! Unit tests for [`FieldValue`] and [`field_deserialize_thunk`].

use super::*;

fn parse(toml_text: &str) -> AuthoredScriptFields {
    AuthoredScriptFields::parse(toml_text.as_bytes()).expect("valid TOML")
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
    let (status, demo) = run_thunk(b"speed = 4.5\nname = \"knob\"\ncount = 9\n");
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
    let (status, demo) = run_thunk(b"count = 3\n");
    assert!(status.is_ok());
    assert_eq!(demo.speed, 0.0);
    assert_eq!(demo.name, "");
    assert_eq!(demo.count, 3);
}

#[test]
fn empty_payload_is_ok_and_keeps_all_defaults() {
    let (status, demo) = run_thunk(b"");
    assert!(status.is_ok());
    assert_eq!(demo, Demo::default());
}

#[test]
fn null_payload_is_ok_and_keeps_all_defaults() {
    let mut demo = Demo::default();
    // SAFETY: a zero-length payload; the thunk never dereferences the null ptr.
    let status = unsafe {
        field_deserialize_thunk::<Demo>((&mut demo as *mut Demo).cast(), core::ptr::null(), 0)
    };
    assert!(status.is_ok());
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
    let (status, demo) = run_thunk(b"speed = 1.0\ncount = \"nope\"\n");
    assert_eq!(status, DeserializeStatus::FIELD_TYPE_MISMATCH);
    // `speed` was applied before `count` failed; the instance is partially
    // applied, which is why the router must drop (never attach) it.
    assert_eq!(demo.speed, 1.0);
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
//                i32, i64, u8, u16, u32, u64, f32, f64), bool, char, String, and
//                the glam vectors Vec2, Vec3, Vec4 and Quat
//        = note: reference and collection fields are not yet supported ...
//
// The message body comes from the `#[diagnostic::on_unimplemented]` on
// `FieldValue`. (Asserted here as documentation rather than via `trybuild`, to
// avoid a heavy compile-fail harness in this crate.)
