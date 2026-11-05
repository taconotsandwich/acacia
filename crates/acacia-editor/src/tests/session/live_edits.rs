use super::*;

use acacia_binary::Table;
use acacia_node::{TransformData3D, set_component_table_enabled};

fn light(weight: f64) -> Value {
    let mut light = Table::new();
    light.insert("weight".to_string(), Value::Float(weight));
    Value::Table(light)
}

/// Lamp, a 3D node with a Light of weight 1.
fn lamp() -> NodeData {
    let mut components = Table::new();
    components.insert("Light".to_string(), light(1.0));
    NodeData {
        id: Uuid::from_u128(1),
        name: "Lamp".into(),
        order: 0,
        parent: None,
        dimension: Some("3d".into()),
        transform_3d: Some(TransformData3D::default()),
        transform_2d: None,
        components,
        scripts: Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn edits_after(change: impl FnOnce(&mut NodeData)) -> Vec<LiveNodeEdit> {
    let before = lamp();
    let mut after = before.clone();
    change(&mut after);
    live_edits(None, &before, &after)
}

#[test]
fn an_unchanged_node_needs_no_edit() {
    assert_eq!(edits_after(|_| {}), []);
}

#[test]
fn each_changed_part_is_one_edit() {
    assert_eq!(
        edits_after(|node| node.name = "Lantern".into()),
        [LiveNodeEdit::Name]
    );
    assert_eq!(
        edits_after(|node| {
            node.components.insert(
                DISABLED_COMPONENT_KEY.to_string(),
                Value::Table(Table::new()),
            );
        }),
        [LiveNodeEdit::Active]
    );
    assert_eq!(
        edits_after(|node| node.transform_3d.as_mut().unwrap().position = [1.0, 2.0, 3.0]),
        [LiveNodeEdit::Transform]
    );
    assert_eq!(
        edits_after(|node| {
            node.scripts
                .insert("Spin".to_string(), Value::Table(Table::new()));
        }),
        [LiveNodeEdit::Scripts]
    );
}

#[test]
fn a_component_edit_names_its_fields_or_its_enable_bit() {
    assert_eq!(
        edits_after(|node| {
            node.components.insert("Light".to_string(), light(2.0));
        }),
        [LiveNodeEdit::ComponentFields("Light".to_string())]
    );
    assert_eq!(
        edits_after(|node| {
            let light = node.components.get_mut("Light").unwrap();
            set_component_table_enabled(light.as_table_mut().unwrap(), false);
        }),
        [LiveNodeEdit::ComponentEnabled("Light".to_string())]
    );
}

#[test]
fn an_added_or_removed_component_is_an_edit() {
    assert_eq!(
        edits_after(|node| {
            node.components
                .insert("Fan".to_string(), Value::Table(Table::new()));
        }),
        [LiveNodeEdit::ComponentFields("Fan".to_string())]
    );
    assert_eq!(
        edits_after(|node| {
            node.components.remove("Light");
        }),
        [LiveNodeEdit::ComponentRemoved("Light".to_string())]
    );
}

#[test]
fn the_named_part_goes_first_and_once() {
    let before = lamp();
    let mut after = before.clone();
    after.name = "Lantern".into();
    after.transform_3d.as_mut().unwrap().position = [1.0, 2.0, 3.0];

    assert_eq!(
        live_edits(Some(LiveNodeEdit::Transform), &before, &after),
        [LiveNodeEdit::Transform, LiveNodeEdit::Name]
    );
    assert_eq!(
        live_edits(Some(LiveNodeEdit::Active), &before, &before),
        [LiveNodeEdit::Active]
    );
}
