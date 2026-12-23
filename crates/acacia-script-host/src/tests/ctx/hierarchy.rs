use super::*;
use crate::ctx::ReparentMode;
use crate::{mask::Callback, reference::NodePath};
use acacia_ecs::Access;

// ---- Hierarchy: parent / children / is_alive -------------------

#[test]
fn hierarchy_parent_children_find_and_is_alive() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");

    let root = world.spawn();
    let child_a = world.spawn();
    let child_b = world.spawn();
    world.add_component(child_a, Name("childA".to_string()));
    world.set_parent(child_a, root);
    world.set_parent(child_b, root);
    crate::test_support::mark_nodes(&mut world, &[root, child_a, child_b]);

    let doomed = world.spawn();
    world.despawn(doomed);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(root, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(ctx.parent(child_a), Some(root));
    assert_eq!(ctx.parent(root), None);

    let kids = ctx.children(root);
    assert_eq!(kids.len(), 2);
    assert!(kids.contains(&child_a) && kids.contains(&child_b));
    assert!(ctx.children(child_a).is_empty());

    assert_eq!(
        crate::ctx::World::find_by_name(&ctx, "childA", ActivityPolicy::Active),
        Some(child_a)
    );
    assert_eq!(
        crate::ctx::World::find_by_name(&ctx, "nope", ActivityPolicy::Active),
        None
    );

    assert!(ctx.is_alive(root));
    assert!(!ctx.is_alive(doomed));
}

// ---- Structural commands: set_parent (deferred) ----------------------------

#[test]
fn set_parent_defers_until_flush() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    let root = world.spawn();
    let child = world.spawn();
    let self_entity = world.spawn();

    let _ = script_commands::take_commands();
    script_commands::enter_deferred();

    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(self_entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.reparent(child, Some(root), ReparentMode::KeepLocalPose);
        assert_eq!(ctx.parent(child), None, "not wired before flush");
    }
    assert!(world.get_component::<Parent>(child).is_none());

    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    assert_eq!(world.get_component::<Parent>(child).unwrap().0, root);
}

// ---- NodePath lookup: get_node / get_node_on / get_world_node --------------

#[test]
fn get_node_and_get_node_on_resolve_relative_paths_and_self() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");

    let root = world.spawn();
    let arm = world.spawn();
    let hand = world.spawn();
    let sibling = world.spawn();
    let doomed = world.spawn();

    world.add_component(root, Name("Hero".to_string()));
    world.add_component(arm, Name("Arm".to_string()));
    world.add_component(hand, Name("Hand".to_string()));
    world.add_component(sibling, Name("Other".to_string()));
    world.set_parent(arm, root);
    world.set_parent(hand, arm);
    world.set_active(hand, false);
    world.despawn(doomed);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(root, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    let arm_path = NodePath::new("Arm").unwrap();
    let hand_path = NodePath::new("Arm/Hand").unwrap();
    let child_hand_path = NodePath::new("Hand").unwrap();
    let missing_path = NodePath::new("Arm/Foot").unwrap();
    let sibling_path = NodePath::new("Other").unwrap();

    assert_eq!(ctx.get_node(&NodePath::THIS), Some(root));
    assert_eq!(ctx.get_node(&arm_path), Some(arm));
    assert_eq!(ctx.get_node(&hand_path), Some(hand));
    assert_eq!(ctx.get_node(&missing_path), None);
    assert_eq!(ctx.get_node(&sibling_path), None);

    assert_eq!(ctx.get_node_on(arm, &NodePath::THIS), Some(arm));
    assert_eq!(ctx.get_node_on(arm, &child_hand_path), Some(hand));
    assert_eq!(ctx.get_node_on(arm, &missing_path), None);
    assert_eq!(ctx.get_node_on(doomed, &NodePath::THIS), None);
    assert_eq!(ctx.get_node_on(doomed, &child_hand_path), None);

    let dead_ctx = ScriptCtx::new(doomed, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert_eq!(dead_ctx.get_node(&NodePath::THIS), None);
}

#[test]
fn node_path_lookups_work_under_declared_access() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    let name_id = world.register_component::<Name>("Name");
    let parent_id = world.register_component::<Parent>("Parent");
    let children_id = world.register_component::<Children>("Children");

    let root = world.spawn();
    let child = world.spawn();
    world.add_component(root, Name("Root".to_string()));
    world.add_component(child, Name("Child".to_string()));
    world.set_parent(child, root);
    let marker_id = crate::test_support::mark_nodes(&mut world, &[root, child]);

    let mut access = Access::new();
    access.add_component_read(marker_id);
    access.add_component_read(name_id);
    access.add_component_read(parent_id);
    access.add_component_read(children_id);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new_declared(
        root,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &access,
        &seams,
        "test::PathReader",
        Callback::Update,
    );

    assert_eq!(ctx.get_node(&NodePath::THIS), Some(root));
    assert_eq!(ctx.get_node(&NodePath::new("Child").unwrap()), Some(child));
    assert_eq!(ctx.get_node_on(root, &NodePath::new("Child").unwrap()), Some(child));
    assert_eq!(
        crate::ctx::World::get_node(&ctx, &NodePath::new("Root/Child").unwrap()),
        Some(child)
    );
}
