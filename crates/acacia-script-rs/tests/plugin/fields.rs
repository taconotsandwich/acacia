//! The `#[field]` half of the macro contract: runtime field metadata, list
//! (`Vec<T>`) stamping, the deserialize thunk on scalars and lists, and the
//! `Default`-rendered defaults baked into the manifest.

use acacia_binary::{Table, Value, binary_value::encode_table};
use acacia_script_rs::{FieldContainer, FieldKind};
use acacia_scripting_core::glam::Vec3;

use super::{Collector, Holder, Mover, derived, id_of, load};

#[test]
fn deserialize_thunk_applies_authored_fields() {
    let registry = load();

    // A no-`#[field]` script: an empty payload is OK and changes nothing.
    let mover = registry.get(id_of(&derived("Mover"))).unwrap();
    let mut mv = Mover::default();
    let empty = encode_table(&Table::new()).unwrap();
    // SAFETY: live instance; `empty` is a canonical empty AVAL table payload and
    // is valid for its length.
    let status = (mover.deserialize())(&mut mv, &empty);
    assert!(status.is_ok());
    assert_eq!(mv.ticks, 0);

    // A script with `#[field]`s: the authored values are read onto the instance,
    // and the non-`#[field]` member is left at its Default. The runtime feeds the
    // thunk the AVAL table bytes the pack/staging path produces, not TOML text, so
    // the payload is authored as AVAL here too.
    let holder = registry.get(id_of(&derived("Holder"))).unwrap();
    let payload = encode_table(&Table::from([
        ("label".to_string(), Value::Integer(7)),
        ("name".to_string(), Value::String("knob".to_string())),
    ]))
    .unwrap();
    let mut h = Holder::default();
    // SAFETY: live instance; `payload` is valid for its length.
    let status = (holder.deserialize())(&mut h, &payload);
    assert!(status.is_ok());
    assert_eq!(h.label, 7);
    assert_eq!(h.name, "knob");
    assert!(h.target.is_unset(), "an unauthored reference stays unset");
    assert!(!h._internal, "a non-#[field] member stays Default");

    // A wrong-typed authored value (a string where `label: u32` is expected) is a
    // hard field-type mismatch, even though the payload itself decodes cleanly.
    let bad = encode_table(&Table::from([(
        "label".to_string(),
        Value::String("not a number".to_string()),
    )]))
    .unwrap();
    let mut h2 = Holder::default();
    // SAFETY: live instance; `bad` is valid for its length.
    let status = (holder.deserialize())(&mut h2, &bad);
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
        .map(|f| (f.name.as_str(), f.kind, f.container == FieldContainer::List))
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
        .map(|f| (f.name.as_str(), f.kind, f.container == FieldContainer::List))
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
    let payload = encode_table(&Table::from([
        (
            "weights".to_string(),
            Value::Array(vec![Value::Float(1.5), Value::Integer(2)]),
        ),
        (
            "tags".to_string(),
            Value::Array(vec![
                Value::String("alpha".to_string()),
                Value::String("beta".to_string()),
            ]),
        ),
        (
            "waypoints".to_string(),
            Value::Array(vec![Value::Array(vec![
                Value::Float(1.0),
                Value::Float(2.0),
                Value::Float(3.0),
            ])]),
        ),
        (
            "targets".to_string(),
            Value::Array(vec![Value::String(id.to_string())]),
        ),
    ]))
    .unwrap();
    let mut c = Collector::default();
    // SAFETY: live instance; `payload` is valid for its length.
    let status = (collector.deserialize())(&mut c, &payload);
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
    let empty = encode_table(&Table::from([(
        "tags".to_string(),
        Value::Array(Vec::new()),
    )]))
    .unwrap();
    let mut c2 = Collector::default();
    // SAFETY: live instance; `empty` is valid for its length.
    let status = (collector.deserialize())(&mut c2, &empty);
    assert!(status.is_ok());
    assert!(c2.tags.is_empty());

    let bad = encode_table(&Table::from([(
        "weights".to_string(),
        Value::Array(vec![Value::Float(1.0), Value::String("nope".to_string())]),
    )]))
    .unwrap();
    let mut c3 = Collector::default();
    // SAFETY: live instance; `bad` is valid for its length.
    let status = (collector.deserialize())(&mut c3, &bad);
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
    let defaults: Vec<(&str, Option<&Value>)> = holder
        .fields()
        .iter()
        .map(|f| (f.name.as_str(), f.default.as_ref()))
        .collect();
    assert_eq!(
        defaults,
        [
            ("label", Some(&Value::Integer(0))),
            ("name", Some(&Value::String(String::new()))),
            ("target", Some(&Value::String(String::new()))),
        ]
    );

    // List fields default to empty arrays - a value in its own right, distinct
    // from an absent default.
    let collector = registry.get(id_of(&derived("Collector"))).unwrap();
    for field in collector.fields() {
        let expected = if field.container == FieldContainer::List {
            Value::Array(Vec::new())
        } else {
            Value::String(String::new())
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
