//! Descriptor equivalence: the check a component migration passes before its
//! hand-written registration is deleted.
//!
//! Descriptor ids are cross-process contracts — the managed side and baked
//! assets address a component by its UUIDv5 `DescriptorId`, and a field by the
//! `FieldId` derived from the same key plus the field path — so replacing a
//! hand-written registration is only safe when the replacement reproduces every
//! id, the field order, the field schema and both codecs exactly.
//!
//! [`descriptor_report`] renders all of that as one diffable string with the
//! ids spelled as UUID literals. A migration pins the hand-written report,
//! swaps in the derive, and the pin keeps failing until the derive reproduces
//! it byte for byte. [`assert_registrations_equivalent`] does the same check
//! live against both registrations while they coexist.

use alloc::format;
use alloc::string::{String, ToString};
use core::fmt::Write;

use acacia_api_desc::{ComponentDescriptor, DescriptorKey, FieldDescriptor, FieldId, FieldType};
use acacia_binary::Value;
use acacia_core::Entity;
use acacia_ecs::World;

use crate::registry::NodeComponentDescriptor;

/// The canonical text form of a component descriptor: stable ids as UUID
/// literals, then one block per field in declaration order.
pub fn descriptor_report(descriptor: &ComponentDescriptor) -> String {
    let mut report = String::new();
    let _ = writeln!(report, "component {}", descriptor.name);
    let _ = writeln!(report, "key {}", descriptor.key);
    let _ = writeln!(report, "id {}", descriptor.id);
    let _ = writeln!(report, "display {}", descriptor.display_name);
    let _ = writeln!(report, "category {:?}", descriptor.category);
    let _ = writeln!(report, "classification {:?}", descriptor.classification);
    let _ = writeln!(report, "dimension {:?}", descriptor.dimension);
    let _ = writeln!(report, "required {}", descriptor.required.len());
    let _ = writeln!(report, "layout_hash {:?}", descriptor.layout_hash);
    write_fields(&mut report, &descriptor.key, &descriptor.fields, "");
    report
}

/// The cross-process part of [`descriptor_report`]: the descriptor key, its
/// `DescriptorId`, and the `FieldId` of every field path in declaration order.
/// A pin of this text fails when a key, a field name or the field order would
/// re-seed an id, and leaves schema and display changes to their own tests.
pub fn descriptor_id_report(descriptor: &ComponentDescriptor) -> String {
    let mut report = String::new();
    let _ = writeln!(report, "key {}", descriptor.key);
    let _ = writeln!(report, "id {}", descriptor.id);
    write_field_ids(&mut report, &descriptor.key, &descriptor.fields, "");
    report
}

/// The canonical text form of an authored value: one sorted line per table
/// entry, each tagged with its value kind.
pub fn value_report(value: &Value) -> String {
    let mut report = String::new();
    write_value(&mut report, value, 0);
    report
}

/// The full text form of a registration: its descriptor, its default value, and
/// the value its encoder produces for `sample`.
pub fn registration_report(
    registration: &NodeComponentDescriptor,
    world: &World,
    sample: Entity,
) -> String {
    let mut report = descriptor_report(&registration.component_descriptor);
    let _ = writeln!(report, "default");
    let _ = write!(report, "{}", indent(&default_report(registration)));
    let _ = writeln!(report, "encoded");
    let _ = write!(
        report,
        "{}",
        indent(&encoded_report(registration, world, sample))
    );
    report
}

/// Assert two registrations of the same component are interchangeable.
///
/// Compares the descriptor reports (ids, field order, schema, attributes), the
/// default values, the encoding of `sample`, and the value each decoder
/// reproduces after a round trip through the other's encoding.
pub fn assert_registrations_equivalent(
    legacy: &NodeComponentDescriptor,
    derived: &NodeComponentDescriptor,
    world: &mut World,
    sample: Entity,
) {
    let legacy_report = registration_report(legacy, world, sample);
    let derived_report = registration_report(derived, world, sample);
    assert_eq!(
        legacy_report, derived_report,
        "derived registration for '{}' differs from the hand-written one",
        legacy.name
    );

    let encoded = encode(legacy, world, sample).expect("the sample entity carries the component");
    let legacy_round_trip = round_trip(legacy, world, &encoded);
    let derived_round_trip = round_trip(derived, world, &encoded);
    assert_eq!(
        legacy_round_trip, derived_round_trip,
        "derived decoder for '{}' round-trips differently from the hand-written one",
        legacy.name
    );
}

fn round_trip(
    registration: &NodeComponentDescriptor,
    world: &mut World,
    encoded: &Value,
) -> String {
    let entity = world.spawn();
    match (registration.deserialize_fn)(world, entity, encoded) {
        Ok(()) => encoded_report(registration, world, entity),
        Err(error) => format!("decode error: {error}\n"),
    }
}

fn encode(registration: &NodeComponentDescriptor, world: &World, entity: Entity) -> Option<Value> {
    let serialize_fn = registration
        .serialize_fn
        .as_ref()
        .expect("an authoring registration carries an encoder");
    serialize_fn(world, entity).expect("encoding an authored component cannot fail")
}

fn encoded_report(registration: &NodeComponentDescriptor, world: &World, entity: Entity) -> String {
    match encode(registration, world, entity) {
        Some(value) => value_report(&value),
        None => "absent\n".to_string(),
    }
}

fn default_report(registration: &NodeComponentDescriptor) -> String {
    match &registration.default_fn {
        Some(default_fn) => {
            value_report(&default_fn().expect("building a default value cannot fail"))
        }
        None => "absent\n".to_string(),
    }
}

fn write_fields(
    report: &mut String,
    key: &DescriptorKey,
    fields: &[FieldDescriptor],
    prefix: &str,
) {
    for (index, field) in fields.iter().enumerate() {
        let path = field_path(prefix, field);
        let _ = writeln!(report, "field {index} {path}");
        let _ = writeln!(report, "  id {}", FieldId::from_component_field(key, &path));
        let _ = writeln!(report, "  type {}", field_type_name(&field.ty));
        let _ = writeln!(report, "  display {}", field.display_name);
        let _ = writeln!(report, "  default {:?}", field.default_value);
        let _ = writeln!(report, "  attributes {:?}", field.attributes);
        let _ = writeln!(report, "  visibility {:?}", field.visibility);
        if let FieldType::Table { fields } = &field.ty {
            write_fields(report, key, fields, &path);
        }
    }
}

fn write_field_ids(
    report: &mut String,
    key: &DescriptorKey,
    fields: &[FieldDescriptor],
    prefix: &str,
) {
    for (index, field) in fields.iter().enumerate() {
        let path = field_path(prefix, field);
        let _ = writeln!(report, "field {index} {path}");
        let _ = writeln!(report, "  id {}", FieldId::from_component_field(key, &path));
        if let FieldType::Table { fields } = &field.ty {
            write_field_ids(report, key, fields, &path);
        }
    }
}

fn field_path(prefix: &str, field: &FieldDescriptor) -> String {
    if prefix.is_empty() {
        field.name.clone()
    } else {
        format!("{prefix}.{}", field.name)
    }
}

fn field_type_name(ty: &FieldType) -> String {
    match ty {
        FieldType::Array { element } => format!("Array<{}>", field_type_name(element)),
        FieldType::Table { fields } => format!("Table({})", fields.len()),
        other => format!("{other:?}"),
    }
}

fn write_value(report: &mut String, value: &Value, depth: usize) {
    let pad = "  ".repeat(depth);
    match value {
        Value::Table(table) => {
            let _ = writeln!(report, "{pad}table");
            for (key, entry) in table {
                let _ = write!(report, "{pad}  {key} = ");
                write_scalar_or_nested(report, entry, depth + 1);
            }
        }
        other => {
            let _ = write!(report, "{pad}");
            write_scalar_or_nested(report, other, depth);
        }
    }
}

fn write_scalar_or_nested(report: &mut String, value: &Value, depth: usize) {
    match value {
        Value::String(text) => {
            let _ = writeln!(report, "string {text:?}");
        }
        Value::Integer(number) => {
            let _ = writeln!(report, "int {number}");
        }
        Value::Float(number) => {
            let _ = writeln!(report, "float {number:?}");
        }
        Value::Boolean(flag) => {
            let _ = writeln!(report, "bool {flag}");
        }
        Value::Datetime(text) => {
            let _ = writeln!(report, "datetime {text}");
        }
        Value::Array(values) => {
            let _ = writeln!(report, "array {}", values.len());
            for entry in values {
                write_value(report, entry, depth + 1);
            }
        }
        Value::Table(_) => {
            let _ = writeln!(report);
            write_value(report, value, depth + 1);
        }
    }
}

fn indent(text: &str) -> String {
    text.lines()
        .map(|line| format!("  {line}\n"))
        .collect::<String>()
}
