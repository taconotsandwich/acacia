use super::*;
use acacia_editor_play::LiveNodeEdit;
use acacia_node::NodeComponentRegistry;

/// Play owns the pose of a body it moves. Editing an unrelated component
/// during play must leave that pose alone and still reach the game.
#[test]
fn apply_node_keeps_the_runtime_pose_when_another_component_is_edited() {
    crate::initialize_editor_registry();
    let project = physics_project();
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new(LINKED);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    backend.step(30).unwrap();
    let fallen = body_y(&backend.snapshot().unwrap());
    assert!(fallen < 4.0, "the body falls during play, y = {fallen}");

    let edit = live_collider_edit(&backend, &world.nodes[0], |collider| {
        assert!(
            shape_table(collider)
                .insert("radius".to_string(), acacia_binary::Value::Float(0.75))
                .is_some()
        );
    });
    backend
        .apply_node(&edit, &LiveNodeEdit::ComponentFields("Collider3D".to_string()))
        .unwrap();

    assert_eq!(body_y(&backend.snapshot().unwrap()), fallen);
    let world = backend.play_session().unwrap().world();
    let entity = world.lookup_by_id(node_id).unwrap();
    assert_eq!(
        world.get_component::<Collider3D>(entity).as_deref(),
        Some(&Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 0.75 }))
    );
}

/// A section toggle during play reaches the game as that component's enable
/// bit alone: its fields and the body's pose keep the state play gave them.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit live apply writes"
)]
fn apply_node_sets_only_the_enable_bit_of_the_named_component() {
    crate::initialize_editor_registry();
    let project = physics_project();
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new(LINKED);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    backend.step(30).unwrap();
    let fallen = body_y(&backend.snapshot().unwrap());
    let live_collider = |backend: &RuntimePlayBackend| {
        let world = backend.play_session().unwrap().world();
        let entity = world.lookup_by_id(node_id).unwrap();
        (
            world.get_component::<Collider3D>(entity).as_deref().cloned(),
            world.is_component_enabled::<Collider3D>(entity),
        )
    };
    let (collider, enabled) = live_collider(&backend);
    assert!(enabled);

    let edit = live_collider_edit(&backend, &world.nodes[0], |collider| {
        shape_table(collider).insert("radius".to_string(), acacia_binary::Value::Float(0.75));
        acacia_node::set_component_table_enabled(collider, false);
    });
    backend
        .apply_node(&edit, &LiveNodeEdit::ComponentEnabled("Collider3D".to_string()))
        .unwrap();

    assert_eq!(live_collider(&backend), (collider, false));
    assert_eq!(body_y(&backend.snapshot().unwrap()), fallen);
}

/// A component the editor removes during play leaves the live node, named by
/// the key the editor stores it under or the one the game does.
#[test]
fn apply_node_removes_the_named_component_from_the_live_node() {
    crate::initialize_editor_registry();
    let project = physics_project();
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let entered = || {
        let mut backend = RuntimePlayBackend::new(LINKED);
        backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
        backend
    };
    let stored = {
        let backend = entered();
        let world = backend.play_session().unwrap().world();
        let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
        let collider = registry.get_by_name("Collider3D").unwrap();
        acacia_node::file::component_storage_key(collider.component_descriptor.id)
    };
    for key in ["Collider3D".to_string(), stored] {
        let mut backend = entered();
        let mut edit = live_collider_edit(&backend, &world.nodes[0], |_| {});
        edit.components.remove("Collider3D");

        backend
            .apply_node(&edit, &LiveNodeEdit::ComponentRemoved(key.clone()))
            .unwrap();

        let world = backend.play_session().unwrap().world();
        let entity = world.lookup_by_id(node_id).unwrap();
        assert!(world.get_component::<Collider3D>(entity).is_none(), "removed by {key}");
    }
}

/// `node` with its Collider3D replaced by the live collider after `change`,
/// stored under the component name so a live edit can name it.
fn live_collider_edit(
    backend: &RuntimePlayBackend,
    node: &acacia_node::NodeData,
    change: impl FnOnce(&mut acacia_binary::Table),
) -> acacia_node::NodeData {
    let world = backend.play_session().unwrap().world();
    let entity = world.lookup_by_id(node.id).unwrap();
    let registry = world.get_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("Collider3D").unwrap();
    let mut collider = (descriptor.serialize_fn.clone().unwrap())(world, entity)
        .unwrap()
        .unwrap();
    change(collider.as_table_mut().unwrap());
    let mut edit = node.clone();
    let stored = acacia_node::file::component_storage_key(descriptor.component_descriptor.id);
    assert!(edit.components.remove(&stored).is_some());
    edit.components.insert("Collider3D".to_string(), collider);
    edit
}

/// The `shape` table of a serialized collider.
fn shape_table(collider: &mut acacia_binary::Table) -> &mut acacia_binary::Table {
    collider
        .get_mut("shape")
        .and_then(acacia_binary::Value::as_table_mut)
        .unwrap()
}
