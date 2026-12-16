#[cfg(feature = "dimension-2d")]
use crate::{NODE_FILE_FORMAT as NODE_FORMAT, node_instance::OVERRIDE_SCHEMA};
use crate::{NodeError, NodeFile};
use uuid::Uuid;

use acacia_core::__private::collections::{HashMap, HashSet};

use super::test_support::*;
use super::*;

#[test]
fn remap_is_deterministic_and_collision_free() {
    let root = Uuid::from_u128(1);
    let a = Uuid::from_u128(2);
    let b = Uuid::from_u128(3);
    assert_eq!(remap_descendant_id(root, a), remap_descendant_id(root, a));
    assert_ne!(remap_descendant_id(root, a), remap_descendant_id(root, b));
    assert_ne!(remap_descendant_id(root, a), a);
    // different instance roots produce different expanded ids for the same source node
    assert_ne!(remap_descendant_id(root, a), remap_descendant_id(Uuid::from_u128(9), a));
}

#[test]
fn override_delta_requires_integer_schema() {
    let missing = acacia_binary::Table::new();
    assert!(matches!(
        OverrideDelta::new(Some(&missing)),
        Err(NodeError::MissingOverrideSchema)
    ));

    let wrong_type = table(&[("schema", acacia_binary::Value::String("wrong type".into()))]);
    assert!(matches!(
        OverrideDelta::new(Some(&wrong_type)),
        Err(NodeError::InvalidOverrideSchemaType)
    ));

    const UNSUPPORTED: i64 = crate::node_instance::OVERRIDE_SCHEMA + 1;
    let unsupported = table(&[("schema", acacia_binary::Value::Integer(UNSUPPORTED))]);
    assert!(matches!(
        OverrideDelta::new(Some(&unsupported)),
        Err(NodeError::UnknownOverrideSchema(UNSUPPORTED))
    ));
    assert_eq!(
        NodeError::MissingOverrideSchema.to_string(),
        "instance override delta: version is missing"
    );
    assert_eq!(
        NodeError::UnknownOverrideSchema(UNSUPPORTED).to_string(),
        format!(
            "instance override delta: unsupported version {UNSUPPORTED}; expected {}",
            crate::node_instance::OVERRIDE_SCHEMA
        )
    );

    let delta = override_delta(acacia_binary::Table::new());
    assert!(OverrideDelta::new(Some(&delta)).is_ok());
}

#[test]
fn override_delta_rejects_malformed_section_shapes() {
    let malformed = [
        override_delta(table(&[("components", 1.into())])),
        override_delta(table(&[(
            "components",
            acacia_binary::Value::Table(table(&[("Health", 1.into())])),
        )])),
        override_delta(table(&[(
            "components",
            acacia_binary::Value::Table(table(&[(
                "00000000-0000-0000-0000-000000000001",
                acacia_binary::Value::Table(table(&[("fields", 1.into())])),
            )])),
        )])),
        override_delta(table(&[(
            "nodes",
            acacia_binary::Value::Table(table(&[("not-a-uuid", acacia_binary::Value::Table(table(&[])))])),
        )])),
        override_delta(table(&[(
            "structural",
            acacia_binary::Value::Table(table(&[(
                "removed_components",
                acacia_binary::Value::Table(table(&[("self", "Health".into())])),
            )])),
        )])),
    ];

    for delta in &malformed {
        assert!(matches!(
            OverrideDelta::new(Some(delta)),
            Err(NodeError::InvalidOverrideShape { .. })
        ));
    }
}

#[test]
fn expand_root_component_override() {
    let source = NodeFile {
        header: header(),
        nodes: vec![with_component(
            node(0x10, "Root", None),
            "Health",
            table(&[("max_hp", 100.into())]),
        )],
    };
    let inst = instance_of("p", 0xF0);
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "components".into(),
        acacia_binary::Value::Table(table(&[(
            "Health",
            acacia_binary::Value::Table(table(&[("max_hp", 50.into())])),
        )])),
    );
    let mut inst = inst;
    inst.overrides = Some(override_delta(overrides));

    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    assert_eq!(result.nodes.len(), 1);
    let health = result.nodes[0].components["Health"].as_table().unwrap();
    assert_eq!(health["max_hp"].as_integer(), Some(50));
    // root keeps the instance's id and parent
    assert_eq!(result.nodes[0].id, inst.id);
}

#[test]
fn expand_root_uses_instance_name_and_order() {
    let source = NodeFile {
        header: header(),
        nodes: vec![node(0x10, "SourceRoot", None)],
    };
    let mut inst = instance_of("p", 0xF0);
    inst.name = "authored_instance".into();
    inst.order = 42;

    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();

    assert_eq!(result.nodes[0].id, inst.id);
    assert_eq!(&*result.nodes[0].name, "authored_instance");
    assert_eq!(result.nodes[0].order, 42);
}

#[cfg(feature = "dimension-2d")]
#[test]
fn expand_project_node_instances_uses_project_relative_paths() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let project_root = std::env::temp_dir().join(format!("acacia-node-project-instances-{stamp}"));
    std::fs::create_dir_all(project_root.join("assets/node-assets")).unwrap();
    std::fs::write(
        project_root.join("assets/node-assets/enemy.acacia"),
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000101"
name = "enemy"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000110"
name = "Enemy"
order = 0
dimension = "2d"

[node.components.Health]
max_hp = 100

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
        ),
    )
    .unwrap();
    let world: NodeFile = toml::from_str(&format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "world"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "PlacedEnemy"
order = 7
dimension = "2d"
instance = "assets/node-assets/enemy.acacia"

[node.overrides]
schema = {OVERRIDE_SCHEMA}

[node.overrides.components.Health]
max_hp = 25

[node.transform_2d]
position = [3.0, 4.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
    ))
    .unwrap();

    let (expanded, metas) = expand_project_node_instances(world, &project_root).unwrap();

    assert_eq!(expanded.nodes.len(), 1);
    assert_eq!(&*expanded.nodes[0].name, "PlacedEnemy");
    assert_eq!(expanded.nodes[0].order, 7);
    assert!(expanded.nodes[0].instance.is_none());
    assert!(expanded.nodes[0].overrides.is_none());
    assert_eq!(
        expanded.nodes[0]
            .components
            .get("Health")
            .and_then(acacia_binary::Value::as_table)
            .and_then(|table| table.get("max_hp"))
            .and_then(acacia_binary::Value::as_integer),
        Some(25)
    );
    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].source_path, "assets/node-assets/enemy.acacia");

    let _ = std::fs::remove_dir_all(project_root);
}

#[cfg(feature = "dimension-2d")]
#[test]
fn expand_project_node_instances_rejects_parent_dirs() {
    let world: NodeFile = toml::from_str(&format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "world"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "EscapesProject"
order = 0
dimension = "2d"
instance = "../enemy.acacia"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
    ))
    .unwrap();

    let err = expand_project_node_instances(world, std::path::Path::new("/tmp")).unwrap_err();

    assert!(
        matches!(err, NodeError::IO(ref io) if io.kind() == std::io::ErrorKind::InvalidInput),
        "{err:?}"
    );
}

#[test]
fn expand_nested_descendant_override() {
    let source = NodeFile {
        header: header(),
        nodes: vec![
            node(0x10, "Root", None),
            with_component(
                node(0x11, "Child", Some(0x10)),
                "Health",
                table(&[("max_hp", 100.into())]),
            ),
        ],
    };
    let mut inst = instance_of("p", 0xF0);
    let mut overrides = acacia_binary::Table::new();
    let child_key = Uuid::from_u128(0x11).to_string();
    overrides.insert(
        "nodes".into(),
        acacia_binary::Value::Table(table(&[(
            child_key.as_str(),
            acacia_binary::Value::Table(table(&[(
                "components",
                acacia_binary::Value::Table(table(&[(
                    "Health",
                    acacia_binary::Value::Table(table(&[("max_hp", 25.into())])),
                )])),
            )])),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));

    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    assert_eq!(result.nodes.len(), 2);
    let child = result
        .nodes
        .iter()
        .find(|n| &*n.name == "Child")
        .expect("child present");
    assert_eq!(
        child.components["Health"].as_table().unwrap()["max_hp"].as_integer(),
        Some(25)
    );
    // child reparented under the instance root and remapped
    assert_eq!(child.parent, Some(inst.id));
    assert_eq!(child.id, remap_descendant_id(inst.id, Uuid::from_u128(0x11)));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn expand_root_transform_uses_instance_placement() {
    let source = NodeFile {
        header: header(),
        nodes: vec![node(0x10, "Root", None)],
    };
    let mut inst = instance_of("p", 0xF0);
    inst.transform_3d.as_mut().unwrap().position = [5.0, 6.0, 7.0];
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    assert_eq!(result.nodes[0].transform_3d.as_ref().unwrap().position, [5.0, 6.0, 7.0]);
}

#[test]
fn expand_structural_remove_component() {
    let source = NodeFile {
        header: header(),
        nodes: vec![with_component(
            node(0x10, "Root", None),
            "Speed",
            table(&[("value", 3.into())]),
        )],
    };
    let mut inst = instance_of("p", 0xF0);
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "structural".into(),
        acacia_binary::Value::Table(table(&[(
            "removed_components",
            acacia_binary::Value::Table(table(&[(SELF_KEY, acacia_binary::Value::Array(vec!["Speed".into()]))])),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    assert!(!result.nodes[0].components.contains_key("Speed"));
}

#[test]
fn expand_structural_remove_script() {
    let mut root = node(0x10, "Root", None);
    root.scripts.insert(
        "Game.OwnerScript".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![root],
    };
    let mut inst = instance_of("p", 0xF0);
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "structural".into(),
        acacia_binary::Value::Table(table(&[(
            "removed_scripts",
            acacia_binary::Value::Table(table(&[(
                SELF_KEY,
                acacia_binary::Value::Array(vec!["Game.OwnerScript".into()]),
            )])),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    assert!(!result.nodes[0].scripts.contains_key("Game.OwnerScript"));
}

#[test]
fn expand_structural_removed_node_drops_descendants() {
    let source = NodeFile {
        header: header(),
        nodes: vec![
            node(0x10, "Root", None),
            node(0x11, "Branch", Some(0x10)),
            node(0x12, "Leaf", Some(0x11)),
        ],
    };
    let mut inst = instance_of("p", 0xF0);
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "structural".into(),
        acacia_binary::Value::Table(table(&[(
            "removed_nodes",
            acacia_binary::Value::Array(vec![Uuid::from_u128(0x11).to_string().into()]),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    assert_eq!(result.nodes.len(), 1);
    assert_eq!(result.nodes[0].name, inst.name);
}

#[test]
fn expand_nested_source() {
    let inner = NodeFile {
        header: header(),
        nodes: vec![with_component(
            node(0x20, "InnerRoot", None),
            "Health",
            table(&[("max_hp", 7.into())]),
        )],
    };
    let outer = NodeFile {
        header: header(),
        nodes: vec![node(0x10, "OuterRoot", None), {
            let mut nested = node(0x11, "Nested", Some(0x10));
            nested.instance = Some("inner".into());
            nested
        }],
    };
    let mut resolver = MapResolver(HashMap::from([("inner".to_string(), inner)]));
    let inst = instance_of("outer", 0xF0);
    let mut all = HashMap::from([("outer".to_string(), outer.clone())]);
    let _ = all.remove("outer");
    let result = expand_instance(&inst, &outer, &mut resolver, &mut HashSet::new()).unwrap();
    // OuterRoot + InnerRoot
    assert_eq!(result.nodes.len(), 2);
    let inner_root = result.nodes.iter().find(|n| &*n.name == "Nested").unwrap();
    assert_eq!(
        inner_root.components["Health"].as_table().unwrap()["max_hp"].as_integer(),
        Some(7)
    );
    // nested root id = remap(outer_instance, nested_node) and reparented under outer root
    let nested_expanded = remap_descendant_id(inst.id, Uuid::from_u128(0x11));
    assert_eq!(inner_root.id, nested_expanded);
    assert_eq!(inner_root.parent, Some(inst.id));
}

#[test]
fn expand_cycle_detected() {
    // a -> b -> a
    let a = NodeFile {
        header: header(),
        nodes: vec![{
            let mut n = node(0x10, "A", None);
            n.instance = Some("b".into());
            n
        }],
    };
    let b = NodeFile {
        header: header(),
        nodes: vec![{
            let mut n = node(0x20, "B", None);
            n.instance = Some("a".into());
            n
        }],
    };
    let mut resolver = MapResolver(HashMap::from([("a".to_string(), a.clone()), ("b".to_string(), b)]));
    let inst = instance_of("a", 0xF0);
    let err = expand_instance(&inst, &a, &mut resolver, &mut HashSet::new()).unwrap_err();
    assert!(matches!(err, NodeError::CyclicInstance(_)));
}

#[test]
fn expand_warns_on_orphan_node_override() {
    let source = NodeFile {
        header: header(),
        nodes: vec![node(0x10, "Root", None)],
    };
    let mut inst = instance_of("p", 0xF0);
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "nodes".into(),
        acacia_binary::Value::Table(table(&[(
            Uuid::from_u128(0xDEAD).to_string().as_str(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    assert_eq!(result.warnings.len(), 1);
    assert!(result.warnings[0].contains("not in the source"));
}

#[test]
fn expand_added_node_appended_under_root() {
    let source = NodeFile {
        header: header(),
        nodes: vec![node(0x10, "Root", None)],
    };
    let mut inst = instance_of("p", 0xF0);
    let added = node(0x30, "Extra", None);
    let added_value = acacia_binary::to_value(&added).unwrap();
    let mut overrides = acacia_binary::Table::new();
    overrides.insert(
        "structural".into(),
        acacia_binary::Value::Table(table(&[(
            "added_nodes",
            acacia_binary::Value::Array(vec![added_value]),
        )])),
    );
    inst.overrides = Some(override_delta(overrides));
    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    let extra = result.nodes.iter().find(|n| &*n.name == "Extra").unwrap();
    assert_eq!(extra.parent, Some(inst.id));
}
