use super::*;

// ---- Hierarchy: parent / children / find_node / is_alive -------------------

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

    let doomed = world.spawn();
    world.despawn(doomed);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(
        root,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );

    assert_eq!(ctx.parent(child_a), Some(root));
    assert_eq!(ctx.parent(root), None);

    let kids = ctx.children(root);
    assert_eq!(kids.len(), 2);
    assert!(kids.contains(&child_a) && kids.contains(&child_b));
    assert!(ctx.children(child_a).is_empty());

    assert_eq!(
        ctx.find_node("childA", ActivityPolicyKind::Active),
        Some(child_a)
    );
    assert_eq!(ctx.find_node("nope", ActivityPolicyKind::Active), None);

    assert!(ctx.is_alive(root));
    assert!(!ctx.is_alive(doomed));
}

#[test]
fn find_node_skips_inactive_nodes_unless_included() {
    let mut world = World::new();
    register_hierarchy(&mut world);
    world.register_component::<Name>("Name");

    let root = world.spawn();
    let hidden = world.spawn();
    let shown = world.spawn();
    let parent = world.spawn();
    let child = world.spawn();
    world.add_component(hidden, Name("beacon".to_string()));
    world.add_component(shown, Name("beacon".to_string()));
    world.add_component(child, Name("child".to_string()));
    world.set_parent(child, parent);
    world.set_active(hidden, false);
    world.set_active(parent, false);

    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(
        root,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &seams,
    );

    assert_eq!(
        ctx.find_node("beacon", ActivityPolicyKind::Active),
        Some(shown)
    );
    assert_eq!(
        ctx.find_node("beacon", ActivityPolicyKind::IncludeInactive),
        Some(hidden)
    );
    assert_eq!(ctx.find_node("child", ActivityPolicyKind::Active), None);
    assert_eq!(
        ctx.find_node("child", ActivityPolicyKind::IncludeInactive),
        Some(child)
    );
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
        let mut ctx = ScriptCtx::new(
            self_entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&world),
            &seams,
        );
        ctx.set_parent(child, root);
        assert_eq!(ctx.parent(child), None, "not wired before flush");
    }
    assert!(world.get_component::<Parent>(child).is_none());

    script_commands::flush_core_commands(&mut world);
    script_commands::exit_deferred();

    assert_eq!(world.get_component::<Parent>(child).unwrap().0, root);
}
