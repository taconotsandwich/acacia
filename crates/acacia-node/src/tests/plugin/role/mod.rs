use acacia_binary::{Table, Value};
use acacia_ecs::World;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use uuid::Uuid;

use super::*;
use crate::plugin::{NodeDimension, create_node, ensure_node_runtime, load_node_into_world, save_world_node};
use crate::save::to_toml_string;

const ROLES: [(RoleScope, &str); 3] = [
    (RoleScope::Any, "any"),
    (RoleScope::Client, "client"),
    (RoleScope::Server, "server"),
];

fn role_table(role: Value) -> Value {
    let mut table = Table::new();
    table.insert("role".to_string(), role);
    Value::Table(table)
}

#[test]
fn a_node_role_is_written_as_the_lower_case_role() {
    for (role, text) in ROLES {
        let value = role_table(Value::String(text.to_string()));
        assert_eq!(NodeRole { role }.encode_component(), value);
        assert_eq!(NodeRole::decode_component(&value).unwrap(), NodeRole { role });
    }
}

#[test]
fn a_node_role_without_a_role_is_any() {
    let absent = Value::Table(Table::new());
    assert_eq!(
        NodeRole::decode_component(&absent).unwrap(),
        NodeRole { role: RoleScope::Any }
    );
    assert_eq!(
        NodeRole::default_component_value(),
        role_table(Value::String("any".to_string()))
    );
}

#[test]
fn a_role_that_is_not_one_of_the_three_is_refused() {
    for bad in [
        Value::String("Server".to_string()),
        Value::String(String::new()),
        Value::Integer(2),
    ] {
        let error = NodeRole::decode_component(&role_table(bad)).unwrap_err().to_string();
        assert!(
            error.contains("NodeRole") && error.contains("field 'role' must be any, client or server"),
            "{error}"
        );
    }
}

#[test]
fn every_node_world_registers_the_role_component() {
    let mut world = World::new();
    ensure_node_runtime(&mut world);
    ensure_node_runtime(&mut world);

    let registry = world.resource::<NodeComponentRegistry>();
    let registered = &registry.get_by_name("NodeRole").unwrap().component_descriptor;
    assert_eq!(registered.key.as_str(), "acacia.core.NodeRole");
    assert_eq!(
        registered.key,
        acacia_api_desc::default_descriptor_key_for_component("NodeRole")
    );
    assert_eq!(registered.dimension, acacia_api_desc::ComponentDimension::Any);
    let fields: Vec<_> = registered
        .fields
        .iter()
        .map(|field| (field.name.as_str(), &field.ty))
        .collect();
    assert_eq!(
        fields,
        [(
            "role",
            &acacia_api_desc::enum_field_type!(ROLES.map(|(_, text)| text.to_string()).to_vec())
        )]
    );
}

#[test]
fn a_registered_role_descriptor_is_kept() {
    let mut registry = NodeComponentRegistry::new();
    let mut own = NodeRole::node_component_registration();
    own.component_descriptor.enableable = true;
    registry.register_custom(own);

    register_node_role_descriptor(&mut registry);

    assert!(
        registry
            .get_by_name("NodeRole")
            .unwrap()
            .component_descriptor
            .enableable
    );
}

#[test]
fn node_roles_survive_a_save_and_a_load() {
    let mut source = World::new();
    ensure_node_runtime(&mut source);
    let nodes = ROLES.map(|(role, _)| {
        let node = create_node(&mut source, NodeDimension::General);
        source.assign_id(node);
        source.add_component(node, NodeRole { role });
        node
    });
    let plain = create_node(&mut source, NodeDimension::General);
    source.assign_id(plain);

    let mut saved = nodes.to_vec();
    saved.push(plain);
    let text = to_toml_string(&save_world_node(&source, Uuid::from_u128(1), "Roles", &saved).unwrap()).unwrap();

    let mut loaded = World::new();
    ensure_node_runtime(&mut loaded);
    load_node_into_world(&mut loaded, &text).unwrap();

    for (node, (role, _)) in nodes.into_iter().zip(ROLES) {
        let entity = loaded.lookup_by_id(source.get_entity_id(node).unwrap()).unwrap();
        assert_eq!(*loaded.get_component::<NodeRole>(entity).unwrap(), NodeRole { role });
    }
    let plain = loaded.lookup_by_id(source.get_entity_id(plain).unwrap()).unwrap();
    assert!(loaded.get_component::<NodeRole>(plain).is_none());
}
