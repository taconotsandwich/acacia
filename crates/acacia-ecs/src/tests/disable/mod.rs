use super::*;
use crate::hierarchy::{Children, Parent};

fn inherited_disabled(world: &World, entity: Entity) -> bool {
    world
        .get::<DisabledByParent>(entity)
        .is_some_and(|state| state.0)
}

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_clonable_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
    world
}

#[test]
fn set_active_false_adds_disabled() {
    let mut world = setup_world();
    let entity = world.spawn();

    world.set_active(entity, false);

    assert!(world.get::<Disabled>(entity).is_some());
}

#[test]
fn set_active_true_removes_disabled() {
    let mut world = setup_world();
    let entity = world.spawn();

    world.set_active(entity, false);
    assert!(world.get::<Disabled>(entity).is_some());

    world.set_active(entity, true);
    assert!(world.get::<Disabled>(entity).is_none());
}

#[test]
fn disabled_by_parent_propagates_to_descendants() {
    let mut world = setup_world();
    let parent = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();

    world.set_parent(child, parent);
    world.set_parent(grandchild, child);

    world.set_active(parent, false);

    assert!(world.get::<Disabled>(parent).is_some());
    assert!(inherited_disabled(&world, child));
    assert!(inherited_disabled(&world, grandchild));
}

#[test]
fn disabled_by_parent_removed_on_enable() {
    let mut world = setup_world();
    let parent = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();

    world.set_parent(child, parent);
    world.set_parent(grandchild, child);

    world.set_active(parent, false);
    world.set_active(parent, true);

    assert!(world.get::<Disabled>(parent).is_none());
    assert!(!inherited_disabled(&world, child));
    assert!(!inherited_disabled(&world, grandchild));
}

#[test]
fn child_with_own_disabled_clears_stale_inherited_state_when_parent_enables() {
    let mut world = setup_world();
    let parent = world.spawn();
    let child = world.spawn();

    world.set_parent(child, parent);

    world.set_active(parent, false);
    assert!(inherited_disabled(&world, child));

    world.set_active(child, false);
    assert!(world.get::<Disabled>(child).is_some());

    world.set_active(parent, true);

    assert!(world.get::<Disabled>(parent).is_none());
    assert!(world.get::<Disabled>(child).is_some());
    assert!(!inherited_disabled(&world, child));
}

#[test]
fn dead_entity_is_noop() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.despawn(entity);

    world.set_active(entity, false);
    world.set_active(entity, true);
}

#[test]
fn deep_hierarchy_propagation() {
    let mut world = setup_world();
    let root = world.spawn();
    let level1 = world.spawn();
    let level2 = world.spawn();
    let level3 = world.spawn();

    world.set_parent(level1, root);
    world.set_parent(level2, level1);
    world.set_parent(level3, level2);

    world.set_active(root, false);

    assert!(world.get::<Disabled>(root).is_some());
    assert!(inherited_disabled(&world, level1));
    assert!(inherited_disabled(&world, level2));
    assert!(inherited_disabled(&world, level3));

    world.set_active(root, true);

    assert!(world.get::<Disabled>(root).is_none());
    assert!(!inherited_disabled(&world, level1));
    assert!(!inherited_disabled(&world, level2));
    assert!(!inherited_disabled(&world, level3));
}

#[test]
fn propagate_active_hierarchy_rebuilds_derived_markers() {
    let mut world = setup_world();
    let parent = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();

    world.set_parent(child, parent);
    world.set_parent(grandchild, child);
    world.insert(parent, Disabled);

    assert!(!inherited_disabled(&world, child));

    world.propagate_active_hierarchy();

    assert!(!world.is_active_in_hierarchy(parent));
    assert!(inherited_disabled(&world, child));
    assert!(inherited_disabled(&world, grandchild));

    world.remove::<Disabled>(parent);
    world.propagate_active_hierarchy();

    assert!(world.is_active_in_hierarchy(parent));
    assert!(world.is_active_in_hierarchy(child));
    assert!(world.is_active_in_hierarchy(grandchild));
}

#[test]
fn hierarchy_toggles_do_not_move_descendants_between_archetypes() {
    let mut world = setup_world();
    let root = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();
    world.set_parent(child, root);
    world.set_parent(grandchild, child);

    let child_archetype = world.entity_meta(child).archetype_id;
    let grandchild_archetype = world.entity_meta(grandchild).archetype_id;
    for _ in 0..64 {
        world.set_active(root, false);
        world.set_active(root, true);
    }

    assert_eq!(world.entity_meta(child).archetype_id, child_archetype);
    assert_eq!(
        world.entity_meta(grandchild).archetype_id,
        grandchild_archetype
    );
}

#[test]
fn active_filter_reads_row_local_inherited_state() {
    let mut world = setup_world();
    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);

    let mut active = Vec::new();
    world.query_each::<Entity, Active>(|entity| active.push(entity));
    assert!(active.contains(&root));
    assert!(active.contains(&child));

    world.set_active(root, false);
    active.clear();
    world.query_each::<Entity, Active>(|entity| active.push(entity));
    assert!(!active.contains(&root));
    assert!(!active.contains(&child));

    let conflicting_query = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        world.query_each_mut::<&mut DisabledByParent, Active>(|_| {});
    }));
    assert!(conflicting_query.is_err());
}
