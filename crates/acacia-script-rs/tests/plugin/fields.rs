//! The `#[field]` half of the macro contract: runtime field metadata, list
//! (`Vec<T>`) stamping, the deserialize thunk on scalars and lists, and the
//! `Default`-rendered defaults baked into the manifest.

use acacia_script_rs::FieldKind;
use acacia_scripting_core::glam::Vec3;
use acacia_scripting_core::{encode_fields, AuthoredValue};

use super::{derived, id_of, load, Collector, Holder, Mover};

#[test]
fn deserialize_thunk_applies_authored_fields() {
    let registry = load();

    // A no-`#[field]` script: an empty payload is OK and changes nothing.
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    let mut mv = Mover::default();
    let empty = encode_fields(&[]);
    // SAFETY: live instance; `empty` is a canonical empty field-TLV payload and
    // is valid for its length.
    let status = unsafe {
        (mover.deserialize())((&mut mv as *mut Mover).cast(), empty.as_ptr(), empty.len())
    };
    assert!(status.is_ok());
    assert_eq!(mv.ticks, 0);

    // A script with `#[field]`s: the authored values are read onto the instance,
    // and the non-`#[field]` member is left at its Default. The runtime feeds the
    // thunk the TLV wire bytes the pack/staging path produces, not TOML text, so
    // the payload is authored as TLV here too.
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();
    let payload = encode_fields(&[
        ("label".to_string(), AuthoredValue::Integer(7)),
        ("name".to_string(), AuthoredValue::Str("knob".to_string())),
    ]);
    let mut h = Holder::default();
    // SAFETY: live instance; `payload` is valid for its length.
    let status = unsafe {
        (holder.deserialize())(
            (&mut h as *mut Holder).cast(),
            payload.as_ptr(),
            payload.len(),
        )
    };
    assert!(status.is_ok());
    assert_eq!(h.label, 7);
    assert_eq!(h.name, "knob");
    assert!(h.target.is_unset(), "an unauthored reference stays unset");
    assert!(!h._internal, "a non-#[field] member stays Default");

    // A wrong-typed authored value (a string where `label: u32` is expected) is a
    // hard field-type mismatch, even though the TLV itself decodes cleanly.
    let bad = encode_fields(&[(
        "label".to_string(),
        AuthoredValue::Str("not a number".to_string()),
    )]);
    let mut h2 = Holder::default();
    // SAFETY: live instance; `bad` is valid for its length.
    let status =
        unsafe { (holder.deserialize())((&mut h2 as *mut Holder).cast(), bad.as_ptr(), bad.len()) };
    assert_eq!(
        status,
        acacia_script_rs::DeserializeStatus::FIELD_TYPE_MISMATCH
    );
}

#[test]
fn the_derive_emits_runtime_field_metadata() {
    let registry = load();
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();

    // Field metadata is emitted in declaration order, each with the right kind -
    // including the reference field's `NodeRef` kind. The non-`#[field]` member
    // (`_internal`) is absent.
    let fields = holder.fields();
    let named: Vec<(&str, FieldKind, bool)> = fields
        .iter()
        .map(|f| (f.name.as_str(), f.kind, f.list))
        .collect();
    assert_eq!(
        named,
        [
            ("label", FieldKind::U32, false),
            ("name", FieldKind::String, false),
            ("target", FieldKind::NodeRef, false),
        ]
    );

    // A field-less script emits no field metadata. Missing authored values stay
    // absent so construction applies the script's real `Default` at runtime.
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    assert!(mover.fields().is_empty());
}

#[test]
fn the_derive_stamps_list_fields_as_element_kind_plus_arity() {
    let registry = load();
    let collector = registry.get(id_of(&derived("Collector"))).unwrap();

    // Each `Vec<T>` carries `T`'s kind and the list flag; the scalar alongside
    // them carries the same kind with the flag clear, which is the whole point
    // of keeping element type and arity on separate axes.
    let named: Vec<(&str, FieldKind, bool)> = collector
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.kind, f.list))
        .collect();
    assert_eq!(
        named,
        [
            ("weights", FieldKind::F32, true),
            ("tags", FieldKind::String, true),
            ("waypoints", FieldKind::Vec3, true),
            ("targets", FieldKind::NodeRef, true),
            ("label", FieldKind::String, false),
        ]
    );
}

#[test]
fn the_derive_deserializes_authored_lists() {
    let registry = load();
    let collector = registry.get(id_of(&derived("Collector"))).unwrap();

    let id = "0f7a1d64-5f0e-4c1f-9a3b-2b7c9f1d4e55";
    let payload = encode_fields(&[
        (
            "weights".to_string(),
            AuthoredValue::Array(vec![AuthoredValue::Float(1.5), AuthoredValue::Integer(2)]),
        ),
        (
            "tags".to_string(),
            AuthoredValue::Array(vec![
                AuthoredValue::Str("alpha".to_string()),
                AuthoredValue::Str("beta".to_string()),
            ]),
        ),
        (
            "waypoints".to_string(),
            AuthoredValue::Array(vec![AuthoredValue::Array(vec![
                AuthoredValue::Float(1.0),
                AuthoredValue::Float(2.0),
                AuthoredValue::Float(3.0),
            ])]),
        ),
        (
            "targets".to_string(),
            AuthoredValue::Array(vec![AuthoredValue::Str(id.to_string())]),
        ),
    ]);
    let mut c = Collector::default();
    // SAFETY: live instance; `payload` is valid for its length.
    let status = unsafe {
        (collector.deserialize())(
            (&mut c as *mut Collector).cast(),
            payload.as_ptr(),
            payload.len(),
        )
    };
    assert!(status.is_ok());
    assert_eq!(c.weights, [1.5, 2.0]);
    assert_eq!(c.tags, ["alpha", "beta"]);
    assert_eq!(c.waypoints, [Vec3::new(1.0, 2.0, 3.0)]);
    assert_eq!(c.targets.len(), 1);
    assert_eq!(c.targets[0].uuid().to_string(), id);
    // The scalar alongside the lists was not authored, so it stays at Default.
    assert!(c.label.is_empty());

    // An authored empty array is a value in its own right, and a bad element is
    // a hard mismatch reported against its index.
    let empty = encode_fields(&[("tags".to_string(), AuthoredValue::Array(Vec::new()))]);
    let mut c2 = Collector::default();
    // SAFETY: live instance; `empty` is valid for its length.
    let status = unsafe {
        (collector.deserialize())(
            (&mut c2 as *mut Collector).cast(),
            empty.as_ptr(),
            empty.len(),
        )
    };
    assert!(status.is_ok());
    assert!(c2.tags.is_empty());

    let bad = encode_fields(&[(
        "weights".to_string(),
        AuthoredValue::Array(vec![
            AuthoredValue::Float(1.0),
            AuthoredValue::Str("nope".to_string()),
        ]),
    )]);
    let mut c3 = Collector::default();
    // SAFETY: live instance; `bad` is valid for its length.
    let status = unsafe {
        (collector.deserialize())((&mut c3 as *mut Collector).cast(), bad.as_ptr(), bad.len())
    };
    assert_eq!(
        status,
        acacia_script_rs::DeserializeStatus::FIELD_TYPE_MISMATCH
    );
}

#[test]
fn the_derive_bakes_default_values_into_the_manifest() {
    let registry = load();

    // Scalar and reference fields: the `Default` values, rendered through the
    // same encoding authored values use (a nil reference renders as "").
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();
    let defaults: Vec<(&str, Option<&AuthoredValue>)> = holder
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.default.as_ref()))
        .collect();
    assert_eq!(
        defaults,
        [
            ("label", Some(&AuthoredValue::Integer(0))),
            ("name", Some(&AuthoredValue::Str(String::new()))),
            ("target", Some(&AuthoredValue::Str(String::new()))),
        ]
    );

    // List fields default to empty arrays - a value in its own right, distinct
    // from an absent default.
    let collector = registry.get(id_of(&derived("Collector"))).unwrap();
    for field in collector.fields() {
        let expected = if field.list {
            AuthoredValue::Array(Vec::new())
        } else {
            AuthoredValue::Str(String::new())
        };
        assert_eq!(
            field.default.as_ref(),
            Some(&expected),
            "unexpected default for `{}`",
            field.name
        );
    }

    // A field-less script ships no defaults blob at all.
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    assert!(mover.fields().is_empty());
}
