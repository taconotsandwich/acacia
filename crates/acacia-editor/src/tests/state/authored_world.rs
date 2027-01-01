use super::*;

const NO_ROTATION: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_SCALE: [f32; 3] = [1.0, 1.0, 1.0];
const MOVED_TO: [f32; 3] = [1.0, 2.0, 3.0];

/// A world of three plain nodes, with their ids.
fn plain_world() -> (EditorState, Vec<String>) {
    let ids: Vec<String> = (0..3).map(|_| Uuid::new_v4().to_string()).collect();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(
        ids.iter()
            .enumerate()
            .map(|(index, id)| Node::new(id.clone(), format!("Node {index}")))
            .collect(),
    );
    (state, ids)
}

/// What a change of one node's saved data does to the comparison.
fn moves_after(change: impl FnOnce(&mut Node)) -> Option<Vec<acacia_node::NodeData>> {
    let (mut state, _) = plain_world();
    let earlier = state.authored_world().unwrap();
    change(std::sync::Arc::make_mut(&mut state.nodes[1]));
    state.authored_world().unwrap().edits_since(&earlier)
}

#[test]
fn no_open_world_has_no_authored_world() {
    assert!(EditorState::default().authored_world().is_none());
}

#[test]
fn an_unchanged_world_has_no_edits() {
    let (state, _) = plain_world();
    let world = state.authored_world().unwrap();
    assert_eq!(world.edits_since(&world.clone()), Some(Vec::new()));
}

#[test]
fn a_preview_and_its_way_back_name_the_node_they_moved() {
    let (mut state, ids) = plain_world();
    let start = state.authored_world().unwrap();
    state
        .set_node_transform_preview(&ids[1], MOVED_TO, NO_ROTATION, NO_SCALE)
        .unwrap();
    let previewed = state.authored_world().unwrap();
    let moved = previewed.edits_since(&start).expect("only a transform differs");
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].id.to_string(), ids[1]);
    assert_eq!(moved[0].transform_3d.as_ref().unwrap().position, MOVED_TO);

    let back = start.edits_since(&previewed).expect("only a transform differs");
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].transform_3d.as_ref().unwrap().position, [0.0; 3]);
}

#[test]
fn a_node_renamed_or_turned_off_or_on_is_an_edit() {
    let renamed = moves_after(|node| node.name = "Renamed".into()).expect("only the name differs");
    assert_eq!(renamed.len(), 1);
    assert_eq!(&*renamed[0].name, "Renamed");
    assert!(renamed[0].components.is_empty());

    let off = moves_after(|node| node.active = false).expect("only the state differs");
    assert_eq!(off.len(), 1);
    assert!(off[0].components.contains_key(DISABLED_COMPONENT_KEY));
    let on = component_edits_after(|node| node.active = true).expect("only the state differs");
    assert_eq!(on.len(), 1);
    assert!(on[0].components.is_empty());
}

#[test]
fn the_marker_a_node_turned_off_stores_is_an_edit_too() {
    let (mut state, ids) = plain_world();
    let on = state.authored_world().unwrap();
    state.set_node_active(&ids[1], false).unwrap();
    let off = state.authored_world().unwrap();
    let turned_off = off.edits_since(&on).expect("only the state differs");
    assert!(turned_off[0].components.contains_key(DISABLED_COMPONENT_KEY));
    let turned_on = on.edits_since(&off).expect("only the state differs");
    assert!(turned_on[0].components.is_empty());
}

#[test]
fn a_node_rewritten_as_it_was_has_not_moved() {
    assert_eq!(moves_after(|node| node.position = [0.0; 3]), Some(Vec::new()));
}

#[test]
fn each_part_of_a_transform_is_a_move() {
    let moved = |change: fn(&mut Node)| moves_after(change).map(|moved| moved.len());
    assert_eq!(moved(|node| node.position = MOVED_TO), Some(1));
    assert_eq!(moved(|node| node.rotation = [0.0, 1.0, 0.0, 0.0]), Some(1));
    assert_eq!(moved(|node| node.scale = [2.0; 3]), Some(1));

    let id = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let mut flat = Node::new_with_dimension(id, "Flat", acacia_node::NodeDimension::D2);
    flat.transform_2d = Some(acacia_node::TransformData2D::default());
    state.set_nodes(vec![flat]);
    let earlier = state.authored_world().unwrap();
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .transform_2d
        .as_mut()
        .unwrap()
        .rotation = 0.5;
    let moves = state.authored_world().unwrap().edits_since(&earlier);
    assert_eq!(moves.map(|moved| moved.len()), Some(1));
}

fn level(value: i64) -> acacia_binary::Value {
    acacia_binary::Table::from([("level".to_owned(), acacia_binary::Value::Integer(value))]).into()
}

/// A world whose second node has two components, and what `change` of that
/// node does to the comparison.
fn component_edits_after(change: impl FnOnce(&mut Node)) -> Option<Vec<acacia_node::NodeData>> {
    let (mut state, _) = plain_world();
    let node = std::sync::Arc::make_mut(&mut state.nodes[1]);
    node.active = false;
    node.components.insert("Lamp".into(), level(1));
    node.components.insert("Shade".into(), level(1));
    let earlier = state.authored_world().unwrap();
    change(std::sync::Arc::make_mut(&mut state.nodes[1]));
    state.authored_world().unwrap().edits_since(&earlier)
}

#[test]
fn an_edited_component_is_the_only_one_its_node_names() {
    let edited = component_edits_after(|node| {
        node.components.insert("Lamp".into(), level(2));
    })
    .expect("only a value differs");
    assert_eq!(edited.len(), 1);
    let marker = || (DISABLED_COMPONENT_KEY.to_owned(), acacia_binary::Table::new().into());
    assert_eq!(edited[0].components, [("Lamp".to_owned(), level(2)), marker()].into());

    let moved = component_edits_after(|node| node.position = MOVED_TO).expect("only a transform differs");
    assert_eq!(moved[0].components, [marker()].into());

    let kept = component_edits_after(|node| {
        node.components.insert("Lamp".into(), level(1));
    });
    assert_eq!(kept, Some(Vec::new()));
}

#[test]
fn another_set_of_components_is_more_than_an_edit() {
    assert!(
        component_edits_after(|node| {
            node.components.remove("Lamp");
        })
        .is_none()
    );
    assert!(
        component_edits_after(|node| {
            let lamp = node.components.remove("Lamp").unwrap();
            node.components.insert("Light".into(), lamp);
        })
        .is_none()
    );
}

#[test]
fn a_name_a_state_or_a_component_of_an_instance_is_more_than_an_edit() {
    let (mut state, _) = plain_world();
    let node = std::sync::Arc::make_mut(&mut state.nodes[1]);
    node.instance = Some("assets/a.fbx".into());
    node.components.insert("Lamp".into(), level(1));
    let earlier = state.authored_world().unwrap();
    let node = std::sync::Arc::make_mut(&mut state.nodes[1]);
    node.position = MOVED_TO;
    let moved = state.authored_world().unwrap();
    assert!(moved.edits_since(&earlier).is_some());
    let changes: [fn(&mut Node); 3] = [
        |node| node.name = "Renamed".into(),
        |node| node.active = false,
        |node| {
            node.components.insert("Lamp".into(), level(2));
        },
    ];
    for change in changes {
        let mut state = state.clone();
        change(std::sync::Arc::make_mut(&mut state.nodes[1]));
        assert!(state.authored_world().unwrap().edits_since(&earlier).is_none());
    }
}

#[test]
fn any_other_change_is_more_than_an_edit() {
    let other = |change: fn(&mut Node)| moves_after(change).is_none();
    assert!(other(|node| node.id = Uuid::new_v4().to_string()));
    assert!(other(|node| node.parent_id = Some(Uuid::new_v4().to_string())));
    assert!(other(|node| node.order = 9));
    assert!(other(|node| node.dimension = acacia_node::NodeDimension::General));
    assert!(other(|node| node.transform_2d = Some(Default::default())));
    assert!(other(|node| {
        node.components
            .insert("tag".into(), acacia_binary::Value::Boolean(true));
    }));
    assert!(other(|node| {
        node.scripts.insert("tag".into(), acacia_binary::Value::Boolean(true));
    }));
    assert!(other(|node| {
        let entry = SerializedReferenceEntry::new(1, Vec::new(), Default::default()).unwrap();
        node.refs.insert(1, entry).unwrap();
    }));
    assert!(other(|node| node.instance = Some("assets/a.fbx".into())));
    assert!(other(|node| node.overrides = Some(acacia_binary::Table::new())));
}

#[test]
fn added_reordered_and_reopened_nodes_are_more_than_an_edit() {
    let (mut state, _) = plain_world();
    let earlier = state.authored_world().unwrap();
    state.nodes.swap(0, 2);
    assert!(state.authored_world().unwrap().edits_since(&earlier).is_none());
    state.nodes.swap(0, 2);
    state.nodes.pop();
    assert!(state.authored_world().unwrap().edits_since(&earlier).is_none());

    let (mut state, _) = plain_world();
    let earlier = state.authored_world().unwrap();
    state.world_document.as_mut().unwrap().id = Uuid::new_v4();
    assert!(state.authored_world().unwrap().edits_since(&earlier).is_none());

    let (mut state, _) = plain_world();
    let earlier = state.authored_world().unwrap();
    state.world_document.as_mut().unwrap().name = "Other".into();
    assert!(state.authored_world().unwrap().edits_since(&earlier).is_none());

    let (mut state, _) = plain_world();
    let earlier = state.authored_world().unwrap();
    let settings = &mut state.world_document.as_mut().unwrap().settings;
    settings.extra.insert("fog".into(), acacia_binary::Value::Boolean(true));
    assert!(state.authored_world().unwrap().edits_since(&earlier).is_none());
}
