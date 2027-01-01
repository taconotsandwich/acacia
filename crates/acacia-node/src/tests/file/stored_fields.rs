//! What the field ids of a stored component name, and that a registration
//! brings its own.

use acacia_api_desc::{ComponentDescriptor, DescriptorKey, FieldDescriptor, FieldId, FieldType, FieldVisibility};
use acacia_binary::{Table, Value};
use alloc::string::{String, ToString};
use alloc::{vec, vec::Vec};

use super::StoredFields;
use crate::NodeComponentRegistry;
use crate::file::{ComponentPayloadError, decode_stored_fields};

#[derive(Clone, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
struct Stored {}

fn registry(fields: Vec<FieldDescriptor>) -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Stored>("Stored", fields);
    registry
}

fn component(registry: &NodeComponentRegistry) -> &ComponentDescriptor {
    &registry.get_by_name("Stored").unwrap().component_descriptor
}

fn id(key: &DescriptorKey, path: &str) -> FieldId {
    FieldId::from_component_field(key, path)
}

fn asset() -> FieldType {
    FieldType::AssetRef { asset_type: None }
}

fn nested_fields() -> Vec<FieldDescriptor> {
    let mut hidden = FieldDescriptor::new("hidden", asset());
    hidden.visibility = FieldVisibility::hidden_runtime();
    let inner = vec![
        FieldDescriptor::new("icon", asset()),
        FieldDescriptor::new("size", FieldType::F32),
    ];
    vec![
        FieldDescriptor::new("speed", FieldType::F32),
        hidden,
        FieldDescriptor::new("look", FieldType::Table { fields: inner }),
        FieldDescriptor::new(
            "clips",
            FieldType::Array {
                element: alloc::boxed::Box::new(asset()),
            },
        ),
    ]
}

#[test]
fn stored_fields_name_every_serializable_field_by_its_path() {
    let registry = registry(nested_fields());
    let key = &component(&registry).key;
    let stored = registry.stored_fields("Stored");

    for path in ["speed", "look", "look.icon", "look.size", "clips"] {
        let segments: Vec<String> = path.split('.').map(str::to_string).collect();
        assert_eq!(stored.path(id(key, path)), Some(segments.as_slice()), "{path}");
    }
    for path in ["hidden", "icon", "unknown"] {
        assert_eq!(stored.path(id(key, path)), None, "{path}");
    }
    let references: Vec<_> = stored
        .references
        .iter()
        .map(|field| (field.key.clone(), field.path.as_str()))
        .collect();
    assert_eq!(
        references,
        ["look.icon", "clips"].map(|path| (id(key, path).to_string(), path))
    );
}

/// A nested field and one whose name has a dot share an id, which stays with
/// the one declared first.
#[test]
fn the_first_field_declared_under_an_id_keeps_it() {
    let inner = vec![FieldDescriptor::new("b", FieldType::F32)];
    let nested = FieldDescriptor::new("a", FieldType::Table { fields: inner });
    let dotted = FieldDescriptor::new("a.b", FieldType::F32);
    for (fields, expected) in [
        (vec![nested.clone(), dotted.clone()], vec!["a", "b"]),
        (vec![dotted, nested], vec!["a.b"]),
    ] {
        let registry = registry(fields);
        let descriptor = component(&registry);
        let stored = StoredFields::new(descriptor);
        let expected: Vec<String> = expected.into_iter().map(str::to_string).collect();
        assert_eq!(stored.path(id(&descriptor.key, "a.b")), Some(expected.as_slice()));
    }
}

/// Registering a component again replaces its fields, those already used for a
/// load included.
#[test]
fn a_component_registered_again_decodes_by_its_new_fields() {
    let mut registry = registry(vec![FieldDescriptor::new("old", FieldType::F32)]);
    let key = component(&registry).key.clone();
    let table = |path: &str| {
        let mut table = Table::new();
        table.insert(id(&key, path).to_string(), Value::Float(2.0));
        Value::Table(table)
    };
    let decode = |registry: &NodeComponentRegistry, path: &str| {
        decode_stored_fields(component(registry), registry.stored_fields("Stored"), &table(path))
    };
    assert_eq!(decode(&registry, "old").unwrap()["old"], Value::Float(2.0));
    assert!(decode(&registry, "new").is_err());

    registry.register_with_fields::<Stored>("Stored", vec![FieldDescriptor::new("new", FieldType::F32)]);

    assert_eq!(decode(&registry, "new").unwrap()["new"], Value::Float(2.0));
    assert!(matches!(
        decode(&registry, "old"),
        Err(ComponentPayloadError::UndeclaredFieldId { field_id, .. }) if field_id == id(&key, "old")
    ));
}
