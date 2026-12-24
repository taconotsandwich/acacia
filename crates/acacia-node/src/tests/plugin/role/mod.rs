use acacia_api_desc::{ComponentDescriptor, ComponentDimension, DescriptorKey, FieldDescriptor};
use acacia_binary::{Table, Value};
use acacia_ecs::{ComponentTypeId, World};
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use uuid::Uuid;

use super::*;
use crate::plugin::{NodeDimension, create_node, ensure_node_runtime, load_node_into_world, save_world_node};
use crate::save::to_toml_string;
use crate::{NodeComponentDescriptor, NodeHeader, NodeSettings, stable_component_payload};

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

fn id(number: u128) -> Uuid {
    Uuid::from_u128(number)
}

fn node(number: u128, name: &str, parent: Option<u128>) -> NodeData {
    NodeData {
        parent: parent.map(id),
        ..NodeData::general(id(number), name)
    }
}

fn with_component(mut node: NodeData, key: &str, fields: &[(&str, Value)]) -> NodeData {
    let (key, payload) = stable_component_payload(key, fields).unwrap();
    node.components.insert(key, payload);
    node
}

fn with_role(node: NodeData, role: &str) -> NodeData {
    with_component(node, "acacia.core.NodeRole", &[("role", Value::String(role.into()))])
}

fn file(nodes: Vec<NodeData>) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: id(1000),
            name: "roles".into(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    }
}

fn names(file: &NodeFile) -> Vec<&str> {
    file.nodes.iter().map(|node| &*node.name).collect()
}

#[test]
fn a_node_outside_a_role_is_there_with_its_children_for_the_node_that_names_the_role() {
    let file = file(vec![
        node(5, "Point", Some(4)),
        with_role(node(1, "World", None), "any"),
        with_role(node(2, "Hud", Some(1)), "client"),
        node(3, "Health", Some(2)),
        with_role(node(4, "Spawner", Some(1)), "server"),
        with_role(node(6, "Marker", Some(5)), "any"),
        with_role(node(7, "Timer", Some(5)), "server"),
        node(8, "Ground", Some(1)),
        with_role(node(9, "Director", None), "server"),
    ]);

    let client = nodes_outside_role(&file, RoleScope::Client);
    let expected = [(4, 4), (5, 4), (6, 4), (7, 4), (9, 9)].map(|(node, names)| (id(node), id(names)));
    assert_eq!(client.nodes, expected.into_iter().collect());
    assert_eq!(client.issues, []);

    let server = nodes_outside_role(&file, RoleScope::Server);
    let expected = [(2, 2), (3, 2)].map(|(node, names)| (id(node), id(names)));
    assert_eq!(server.nodes, expected.into_iter().collect());
    assert_eq!(server.issues, []);
}

#[test]
fn a_role_under_the_other_role_is_an_issue_for_both() {
    let file = file(vec![
        with_role(node(1, "Spawner", None), "server"),
        node(2, "Wave", Some(1)),
        with_role(node(3, "Banner", Some(2)), "client"),
        node(4, "Text", Some(3)),
    ]);
    let issues = [RoleIssue {
        node: id(3),
        message: "node 'Banner' is only in the client, but node 'Spawner' above it is only in the server with all \
                  its children, so no game would hold 'Banner'; give both one role, or move 'Banner' out"
            .into(),
    }];

    let client = nodes_outside_role(&file, RoleScope::Client);
    assert_eq!(client.issues, issues);
    assert_eq!(client.nodes, (1..=4).map(|node| (id(node), id(1))).collect());

    let server = nodes_outside_role(&file, RoleScope::Server);
    assert_eq!(server.issues, issues);
    assert!(server.nodes.is_empty());
}

#[test]
fn a_role_that_does_not_decode_is_an_issue_and_names_no_role() {
    let descriptor = NodeRole::component_descriptor();
    let mut mute = node(2, "Mute", None);
    mute.components
        .insert(component_storage_key(descriptor.id), Value::Boolean(true));
    let odd = with_component(
        node(3, "Odd", None),
        "acacia.core.NodeRole",
        &[("Role", Value::String("server".into()))],
    );
    let file = file(vec![
        with_role(node(1, "Spawner", None), "host"),
        mute,
        odd,
        node(4, "Under", Some(1)),
    ]);

    let outside = nodes_outside_role(&file, RoleScope::Client);

    assert!(outside.nodes.is_empty(), "{outside:?}");
    assert_eq!(outside.issues.len(), 3, "{outside:?}");
    for (issue, (number, name)) in outside.issues.iter().zip([(1, "Spawner"), (2, "Mute"), (3, "Odd")]) {
        assert_eq!(issue.node, id(number));
        assert!(
            issue.message.starts_with(&format!("node '{name}': NodeRole: ")),
            "{}",
            issue.message
        );
    }
    assert!(
        outside.issues[0].message.contains("must be any, client or server"),
        "{}",
        outside.issues[0].message
    );
}

/// The load refuses such a file for the parent; the rule only has to end.
#[test]
fn a_node_that_no_root_leads_to_is_not_outside() {
    let file = file(vec![
        with_role(node(1, "Orphan", Some(99)), "server"),
        with_role(node(2, "Loop", Some(3)), "server"),
        node(3, "Back", Some(2)),
    ]);
    assert_eq!(
        nodes_outside_role(&file, RoleScope::Client),
        NodesOutsideRole::default()
    );
}

const ROPE: &str = "acacia.test.Rope";

/// A registry of one component that refers to one node and to a list of nodes,
/// and holds ids that are not references.
fn rope_registry() -> NodeComponentRegistry {
    let mut descriptor = ComponentDescriptor::new(DescriptorKey::new(ROPE).unwrap(), "Rope", ComponentDimension::Any);
    let list = |element| FieldType::Array {
        element: Box::new(element),
    };
    descriptor.fields = vec![
        FieldDescriptor::new("Anchor", FieldType::EntityRef),
        FieldDescriptor::new("Links", list(FieldType::EntityRef)),
        FieldDescriptor::new("Label", FieldType::String),
        FieldDescriptor::new("Labels", list(FieldType::String)),
    ];
    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        "Rope",
        descriptor,
        ComponentTypeId::of::<NodeRole>(),
        Arc::new(|_, _, _| Ok(())),
        Vec::new(),
    ));
    registry
}

fn text(value: impl ToString) -> Value {
    Value::String(value.to_string())
}

fn rope(node: NodeData, anchor: Value, links: Value, label: Value) -> NodeData {
    let labels = Value::Array(vec![label.clone()]);
    with_component(
        node,
        ROPE,
        &[
            ("Anchor", anchor),
            ("Links", links),
            ("Label", label),
            ("Labels", labels),
        ],
    )
}

#[test]
fn removed_nodes_leave_no_component_reference_to_them() {
    let removed = id(0xabcdef);
    let kept = id(2);
    let padded = format!(" {} ", removed.simple().to_string().to_uppercase());
    let mut nodes_file = file(vec![
        node(0xabcdef, "Spawner", None),
        rope(
            node(2, "Lost", None),
            text(removed),
            Value::Array(vec![
                text(removed),
                text(kept),
                text(&padded),
                text(""),
                Value::Integer(3),
            ]),
            text(removed),
        ),
        rope(node(3, "Padded", None), text(&padded), Value::Array(vec![]), text("")),
        rope(
            node(4, "Kept", None),
            text(kept),
            Value::Array(vec![text(kept)]),
            text(""),
        ),
        rope(node(5, "Odd", None), Value::Integer(1), text(removed), text("")),
        with_component(
            node(6, "Unknown", None),
            "acacia.test.Other",
            &[("Anchor", text(removed))],
        ),
    ]);
    nodes_file.nodes[5].scripts = Table::from_iter([("Game.Follower".to_string(), role_table(text(removed)))]);
    let expected = file(vec![
        rope(
            node(2, "Lost", None),
            text(""),
            Value::Array(vec![text(kept), text(""), Value::Integer(3)]),
            text(removed),
        ),
        rope(node(3, "Padded", None), text(""), Value::Array(vec![]), text("")),
        nodes_file.nodes[3].clone(),
        nodes_file.nodes[4].clone(),
        nodes_file.nodes[5].clone(),
    ]);

    let names = remove_nodes(
        &mut nodes_file,
        &HashMap::from_iter([(removed, removed)]),
        &rope_registry(),
    );

    assert_eq!(names, ["Spawner"]);
    assert_eq!(nodes_file, expected);
}

/// The component of [`rope_registry`] with its fields by name, as a file
/// written by hand and the editor's document store it.
#[test]
fn a_component_stored_by_name_refers_to_no_removed_node() {
    let (removed, kept) = (id(1), id(2));
    let stored = |anchor: Value, links: Vec<Value>| {
        Value::Table(Table::from_iter([
            ("Anchor".to_string(), anchor),
            ("Links".to_string(), Value::Array(links)),
            ("Label".to_string(), text(removed)),
            ("Labels".to_string(), Value::Array(vec![text(removed)])),
        ]))
    };
    let mut line = node(3, "Line", None);
    let mut expected = line.clone();
    for name in ["Rope", ROPE, "Unknown"] {
        let before = stored(text(removed), vec![text(removed), text(kept)]);
        let after = match name {
            "Unknown" => before.clone(),
            _ => stored(text(""), vec![text(kept)]),
        };
        line.components.insert(name.to_string(), before);
        expected.components.insert(name.to_string(), after);
    }

    empty_node_references(&mut line, &HashMap::from_iter([(removed, removed)]), &rope_registry());

    assert_eq!(line, expected);
}

const KNOTS: &str = "acacia.test.Knots";

/// A registry of one component whose rows each refer to a node and hold an id
/// that is not a reference.
fn knots_registry() -> NodeComponentRegistry {
    let mut descriptor = ComponentDescriptor::new(DescriptorKey::new(KNOTS).unwrap(), "Knots", ComponentDimension::Any);
    let row = FieldType::Table {
        fields: vec![
            FieldDescriptor::new("Node", FieldType::EntityRef),
            FieldDescriptor::new("Label", FieldType::String),
        ],
    };
    descriptor.fields = vec![FieldDescriptor::new(
        "Knots",
        FieldType::Array { element: Box::new(row) },
    )];
    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        "Knots",
        descriptor,
        ComponentTypeId::of::<NodeRole>(),
        Arc::new(|_, _, _| Ok(())),
        Vec::new(),
    ));
    registry
}

#[test]
fn a_row_that_names_a_removed_node_stays_and_names_no_node() {
    let (removed, kept) = (id(1), id(2));
    let row = |node: Value| {
        Value::Table(Table::from_iter([
            ("Node".to_string(), node),
            ("Label".to_string(), text(removed)),
        ]))
    };
    let knots = |rows| Value::Table(Table::from_iter([("Knots".to_string(), Value::Array(rows))]));
    let mut line = node(3, "Line", None);
    line.components
        .insert(KNOTS.to_string(), knots(vec![row(text(removed)), row(text(kept))]));
    let mut expected = node(3, "Line", None);
    expected
        .components
        .insert(KNOTS.to_string(), knots(vec![row(text("")), row(text(kept))]));

    empty_node_references(&mut line, &HashMap::from_iter([(removed, removed)]), &knots_registry());

    assert_eq!(line, expected);
}

#[test]
fn removed_nodes_are_named_in_file_order() {
    let mut nodes_file = file(vec![
        node(3, "Third", None),
        node(1, "First", None),
        node(2, "Second", None),
        node(4, "Fourth", None),
    ]);
    let removed = remove_nodes(
        &mut nodes_file,
        &[1, 3, 4, 99].map(|node| (id(node), id(node))).into_iter().collect(),
        &NodeComponentRegistry::new(),
    );
    assert_eq!(removed, ["Third", "First", "Fourth"]);
    assert_eq!(names(&nodes_file), ["Second"]);
}

#[test]
fn removing_no_node_leaves_the_file_as_it_was() {
    let mut nodes_file = file(vec![rope(
        node(2, "Line", None),
        text("not an id"),
        Value::Array(vec![text(id(1))]),
        text(""),
    )]);
    let before = nodes_file.clone();
    assert!(remove_nodes(&mut nodes_file, &HashMap::default(), &rope_registry()).is_empty());
    assert_eq!(nodes_file, before);
}
