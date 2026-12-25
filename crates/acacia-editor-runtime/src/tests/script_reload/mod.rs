use super::*;
use acacia_node::{NodeData, NodeHeader, NodeSettings, SerializedReferenceTable};
use uuid::Uuid;

mod live_scripts;

#[test]
fn a_reload_counts_the_managed_scripts_of_its_snapshot() {
    let script = || acacia_binary::Value::Table(acacia_binary::Table::new());
    let node = |scripts: &[&str]| NodeData {
        id: Uuid::new_v4(),
        name: "Entity".into(),
        order: 0,
        parent: None,
        dimension: None,
        transform_3d: None,
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: scripts.iter().map(|name| ((*name).to_owned(), script())).collect(),
        refs: SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    };
    let snapshot = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Reload".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node(&["Game.First", "Game.Second", "game::Native"]),
            node(&[]),
            node(&["Game.First"]),
        ],
    };

    assert_eq!(count_managed_scripts(&snapshot), 3);
}

#[test]
fn reload_snapshot_entities_collects_identified_world_entities() {
    let mut world = World::new();
    let identified = world.spawn();
    world.assign_id(identified);
    let _unidentified = world.spawn();

    assert_eq!(reload_snapshot_entities(&world, &[]), vec![identified]);
    assert_eq!(reload_snapshot_entities(&world, &[identified]), vec![identified]);
}
