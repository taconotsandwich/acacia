use alloc::sync::Arc;

use super::*;
use crate::disable::Disabled;
use crate::world::ComponentHook;
use acacia_core::{ComponentTypeId, RemovalPolicy};

mod clone_declarations;
mod transform_clone;

#[derive(Debug, Clone, Copy, crate::Component)]
struct RequiresParent;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

fn build_chain(world: &mut World, len: usize) -> Vec<Entity> {
    let entities: Vec<Entity> = (0..len).map(|_| world.spawn()).collect();
    for pair in entities.windows(2) {
        let parent = pair[0];
        let child = pair[1];
        world.add_component(child, Parent(parent));
        world.add_component(parent, Children(smallvec::smallvec![child]));
    }
    entities
}

#[test]
fn set_parent_adds_both_sides() {
    let mut world = setup_world();
    let parent = world.spawn();
    let child = world.spawn();

    world.set_parent(child, parent);

    let child_parent = world.get_component::<Parent>(child).unwrap().0;
    assert_eq!(child_parent, parent);

    let parent_children = &world.get_component::<Children>(parent).unwrap().0;
    assert!(parent_children.contains(&child));
}

#[test]
fn set_parent_reparent_updates_old() {
    let mut world = setup_world();
    let parent_a = world.spawn();
    let parent_b = world.spawn();
    let child = world.spawn();

    world.set_parent(child, parent_a);
    let child_archetype = world.entity_meta(child).archetype_id;
    world.set_parent(child, parent_b);

    let a_children = world.get_component::<Children>(parent_a).map(|c| c.0.clone());
    let b_children = &world.get_component::<Children>(parent_b).unwrap().0;

    assert!(
        a_children.is_none_or(|kids| !kids.contains(&child)),
        "old parent should not contain child"
    );
    assert!(b_children.contains(&child), "new parent should contain child");

    let child_parent = world.get_component::<Parent>(child).unwrap().0;
    assert_eq!(child_parent, parent_b);
    assert_eq!(world.entity_meta(child).archetype_id, child_archetype);
}

#[test]
fn set_parent_removes_empty_children() {
    let mut world = setup_world();
    let parent_a = world.spawn();
    let parent_b = world.spawn();
    let child = world.spawn();

    world.set_parent(child, parent_a);
    world.set_parent(child, parent_b);

    // parent_a had only this one child; it should have no Children component now.
    assert!(
        world.get_component::<Children>(parent_a).is_none(),
        "old parent with no remaining children should have Children component removed"
    );
}

#[test]
fn validate_parent_assignment_reports_invalid_entities_and_self_parenting() {
    let mut world = setup_world();
    let child = world.spawn();
    let parent = world.spawn();
    let dead_child = world.spawn();
    let dead_parent = world.spawn();
    world.despawn(dead_child);
    world.despawn(dead_parent);

    assert_eq!(
        world.validate_parent_assignment(dead_child, parent),
        Err(SetParentError::ChildNotAlive)
    );
    assert_eq!(
        world.validate_parent_assignment(child, dead_parent),
        Err(SetParentError::ParentNotAlive)
    );
    assert_eq!(
        world.validate_parent_assignment(child, child),
        Err(SetParentError::SelfParent)
    );
}

#[test]
fn set_parent_rejects_ancestor_cycle_before_mutation() {
    let mut world = setup_world();
    let root = world.spawn();
    let middle = world.spawn();
    let leaf = world.spawn();
    world.set_parent(middle, root);
    world.set_parent(leaf, middle);

    assert_eq!(world.validate_parent_assignment(root, leaf), Err(SetParentError::Cycle));
    let panic = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        world.set_parent(root, leaf);
    }));
    assert!(panic.is_err());

    assert!(world.get_component::<Parent>(root).is_none());
    assert_eq!(world.get_component::<Parent>(middle).unwrap().0, root);
    assert_eq!(world.get_component::<Parent>(leaf).unwrap().0, middle);
    assert_eq!(world.get_component::<Children>(root).unwrap().0.as_slice(), &[middle]);
    assert_eq!(world.get_component::<Children>(middle).unwrap().0.as_slice(), &[leaf]);
    assert!(world.get_component::<Children>(leaf).is_none());
}

#[test]
fn remove_parent_clears_both() {
    let mut world = setup_world();
    let parent = world.spawn();
    let child = world.spawn();

    world.set_parent(child, parent);
    world.remove_parent(child);

    assert!(
        world.get_component::<Parent>(child).is_none(),
        "child should have no Parent after remove_parent"
    );
    assert!(
        world.get_component::<Children>(parent).is_none(),
        "parent should have no Children after the only child is removed"
    );
}

#[test]
fn remove_parent_noop_no_parent() {
    let mut world = setup_world();
    let entity = world.spawn();

    // Must not panic.
    world.remove_parent(entity);

    assert!(world.is_alive(entity));
    assert!(world.get_component::<Parent>(entity).is_none());
}

/// The parent a node hook saw the child placed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::Component)]
#[component(clone = skip)]
struct PlacedUnder(Entity);

fn record_placement(world: &mut World, child: Entity) {
    let parent = world.get_component::<Parent>(child).map(|parent| parent.0);
    if let Some(parent) = parent {
        world.add_component(child, PlacedUnder(parent));
    }
}

fn world_with_set_parent_hook() -> World {
    let mut world = setup_world();
    world.register_component::<PlacedUnder>("PlacedUnder");
    world.insert_resource(crate::node_guard::NodeGuardHooks {
        dimension_lookup: |_, _| None,
        edge_rule: |_, _| true,
        pending_dimension_lookup: None,
        on_set_parent: record_placement,
    });
    world
}

/// The node hooks see every edge `set_parent` places, directly or from a
/// command, once the child hangs under its new parent; removing a parent
/// runs nothing.
#[test]
fn set_parent_runs_the_node_hook_on_the_placed_child() {
    use crate::command::{CommandQueue, Commands};
    use crate::world_access::WorldAccess;

    let mut world = world_with_set_parent_hook();
    let first = world.spawn();
    let second = world.spawn();
    let child = world.spawn();

    world.set_parent(child, first);
    assert_eq!(
        world.get_component::<PlacedUnder>(child).as_deref(),
        Some(&PlacedUnder(first))
    );
    assert!(world.get_component::<PlacedUnder>(first).is_none());

    let mut queue = CommandQueue::new();
    Commands::new(&mut queue, WorldAccess::from_world(&mut world)).set_parent(child, second);
    assert_eq!(
        world.get_component::<PlacedUnder>(child).as_deref(),
        Some(&PlacedUnder(first))
    );
    assert!(queue.apply(&mut world));
    assert_eq!(
        world.get_component::<PlacedUnder>(child).as_deref(),
        Some(&PlacedUnder(second))
    );

    world.remove_component::<PlacedUnder>(child);
    world.remove_parent(child);
    assert!(world.get_component::<PlacedUnder>(child).is_none());
}

#[test]
fn direct_child_despawn_removes_parent_back_reference() {
    let mut world = setup_world();
    let parent = world.spawn();
    let child = world.spawn();
    world.set_parent(child, parent);

    assert!(world.despawn(child));

    assert!(world.is_alive(parent));
    assert!(world.get_component::<Children>(parent).is_none());
}

#[test]
fn direct_parent_despawn_detaches_live_children() {
    let mut world = setup_world();
    world.register_component::<Disabled>("Disabled");
    let parent = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();
    world.set_parent(child, parent);
    world.set_parent(grandchild, child);
    world.set_active(parent, false);

    assert!(world.despawn(parent));

    assert!(world.is_alive(child));
    assert!(world.is_alive(grandchild));
    assert!(world.get_component::<Parent>(child).is_none());
    assert!(world.is_active_in_hierarchy(child));
    assert!(world.is_active_in_hierarchy(grandchild));
}

#[test]
fn direct_parent_despawn_forces_required_parent_dependents_to_detach() {
    let mut world = setup_world();
    world.register_component::<RequiresParent>("RequiresParent");
    assert!(world.component_registry_mut().add_required_by_id(
        ComponentTypeId::of::<RequiresParent>(),
        ComponentTypeId::of::<Parent>(),
        "Parent",
        None,
        RemovalPolicy::Prevent,
    ));
    world.component_registry_mut().rebuild_required_by();

    let parent = world.spawn();
    let child = world.spawn();
    world.set_parent(child, parent);
    world.add_component(child, RequiresParent);

    assert!(world.despawn(parent));

    assert!(world.is_alive(child));
    assert!(world.get_component::<Parent>(child).is_none());
    assert!(world.get_component::<RequiresParent>(child).is_none());
}

#[test]
fn direct_parent_despawn_respects_reentrant_child_reparenting() {
    let mut world = setup_world();
    world.register_component::<RequiresParent>("RequiresParent");
    assert!(world.component_registry_mut().add_required_by_id(
        ComponentTypeId::of::<RequiresParent>(),
        ComponentTypeId::of::<Parent>(),
        "Parent",
        None,
        RemovalPolicy::Prevent,
    ));
    world.component_registry_mut().rebuild_required_by();
    let dying_parent = world.spawn();
    let replacement_parent = world.spawn();
    let child = world.spawn();
    world.set_parent(child, dying_parent);
    world.add_component(child, RequiresParent);

    world.on_remove(
        ComponentTypeId::of::<Parent>(),
        ComponentHook {
            label: "reparent_during_parent_removal",
            callback: Arc::new(move |world, entity| {
                if entity == child && world.is_alive(replacement_parent) {
                    world.set_parent(entity, replacement_parent);
                }
            }),
        },
    );

    assert!(world.despawn(dying_parent));

    assert_eq!(
        world.get_component::<Parent>(child).map(|parent| parent.0),
        Some(replacement_parent)
    );
    assert_eq!(
        world
            .get_component::<Children>(replacement_parent)
            .expect("replacement parent tracks child")
            .0
            .as_slice(),
        &[child]
    );
    assert!(world.get_component::<RequiresParent>(child).is_some());
}

#[test]
fn direct_parent_despawn_keeps_a_child_reparented_under_a_disabled_parent_inactive() {
    let mut world = setup_world();
    let dying_parent = world.spawn();
    let disabled_parent = world.spawn();
    let child = world.spawn();
    world.set_parent(child, dying_parent);
    world.set_active(disabled_parent, false);
    world.on_remove(
        ComponentTypeId::of::<Parent>(),
        ComponentHook {
            label: "reparent_under_disabled_parent",
            callback: Arc::new(move |world, entity| {
                if entity == child && world.is_alive(disabled_parent) {
                    world.set_parent(entity, disabled_parent);
                }
            }),
        },
    );

    assert!(world.despawn(dying_parent));

    assert_eq!(
        world.get_component::<Parent>(child).map(|parent| parent.0),
        Some(disabled_parent)
    );
    assert!(!world.is_active_in_hierarchy(child));
}

#[test]
fn despawn_recursive_subtree() {
    let mut world = setup_world();
    let parent = world.spawn();
    let child_a = world.spawn();
    let child_b = world.spawn();
    let child_c = world.spawn();

    world.set_parent(child_a, parent);
    world.set_parent(child_b, parent);
    world.set_parent(child_c, parent);

    world.despawn_recursive(parent);

    assert!(!world.is_alive(parent));
    assert!(!world.is_alive(child_a));
    assert!(!world.is_alive(child_b));
    assert!(!world.is_alive(child_c));
}

#[test]
fn despawn_recursive_deep() {
    let mut world = setup_world();
    let grandparent = world.spawn();
    let parent = world.spawn();
    let child = world.spawn();

    world.set_parent(parent, grandparent);
    world.set_parent(child, parent);

    world.despawn_recursive(grandparent);

    assert!(!world.is_alive(grandparent));
    assert!(!world.is_alive(parent));
    assert!(!world.is_alive(child));
}

#[test]
fn despawn_recursive_updates_grandparent() {
    let mut world = setup_world();
    let grandparent = world.spawn();
    let parent = world.spawn();
    let child = world.spawn();

    world.set_parent(parent, grandparent);
    world.set_parent(child, parent);

    world.despawn_recursive(parent);

    assert!(world.is_alive(grandparent), "grandparent should still be alive");
    assert!(!world.is_alive(parent), "parent should be dead");
    assert!(!world.is_alive(child), "child should be dead");

    // grandparent's Children should be empty or the component should be removed.
    let grandparent_children = world.get_component::<Children>(grandparent).map(|c| c.0.clone());
    assert!(
        grandparent_children.is_none_or(|kids| kids.is_empty()),
        "grandparent should have no remaining children"
    );
}

#[test]
fn despawn_recursive_dead_entity_noop() {
    let mut world = setup_world();
    let entity = world.spawn();

    world.despawn(entity);
    assert!(!world.is_alive(entity));

    // Must not panic.
    world.despawn_recursive(entity);
}

#[test]
fn a_spawned_child_is_placed_as_set_parent_places_it() {
    let mut world = world_with_set_parent_hook();
    world.register_component::<Disabled>("Disabled");
    let parent = world.spawn();
    let children: Vec<Entity> = (0..20).map(|_| world.spawn_child(parent, (RequiresParent,))).collect();

    assert_eq!(world.get_component::<Children>(parent).unwrap().0[..], children[..]);
    for &child in &children {
        assert_eq!(world.get_component::<Parent>(child).unwrap().0, parent);
        assert!(world.get_component::<RequiresParent>(child).is_some());
        assert_eq!(
            world.get_component::<PlacedUnder>(child).as_deref(),
            Some(&PlacedUnder(parent))
        );
    }

    world.set_active(parent, false);
    let inactive = world.spawn_child(parent, (RequiresParent,));
    assert!(world.is_disabled_by_parent(inactive));
}

/// A hook may place the child while its components go on.
#[test]
fn a_spawned_child_its_own_hook_placed_is_listed_once() {
    let mut world = setup_world();
    world.register_component::<RequiresParent>("RequiresParent");
    let parent = world.spawn();
    let first = world.spawn();
    world.set_parent(first, parent);
    world.on_add(
        ComponentTypeId::of::<Parent>(),
        ComponentHook {
            label: "list_the_child",
            callback: Arc::new(move |world, child| {
                let mut children = world.get_component_mut::<Children>(parent).unwrap();
                children.0.push(child);
            }),
        },
    );

    let child = world.spawn_child(parent, (RequiresParent,));
    assert_eq!(world.get_component::<Children>(parent).unwrap().0[..], [first, child]);
}

#[test]
fn despawning_children_together_takes_their_subtrees_and_leaves_the_rest() {
    let mut world = setup_world();
    let parent = world.spawn();
    let [first, stays, last, inner, elsewhere] = [(); 5].map(|()| world.spawn());
    for child in [first, stays, last] {
        world.set_parent(child, parent);
    }
    world.set_parent(inner, last);

    world.despawn_children(parent, &[first, last, elsewhere]);
    for gone in [first, last, inner, elsewhere] {
        assert!(!world.is_alive(gone));
    }
    assert_eq!(world.get_component::<Children>(parent).unwrap().0[..], [stays]);

    world.despawn_children(parent, &[first, stays]);
    assert!(!world.is_alive(stays));
    assert!(
        world.get_component::<Children>(parent).is_none(),
        "a parent without children has no list"
    );
}

#[test]
fn children_beyond_inline_capacity() {
    #[derive(Debug, Clone, Copy, PartialEq, crate::Component)]
    struct Tag;

    let mut world = setup_world();
    world.register_component::<Tag>("Tag");

    let parent = world.spawn();
    let mut expected_children: Vec<Entity> = Vec::new();

    for _ in 0..10 {
        let child = world.spawn();
        world.set_parent(child, parent);
        expected_children.push(child);
    }

    // Force an archetype move on the parent by adding a new component.
    world.add_component(parent, Tag);

    // Children should all still be present after the archetype move.
    let kids = world.get_component::<Children>(parent).unwrap().0.clone();
    assert_eq!(kids.len(), 10, "should have 10 children after archetype move");
    for expected in &expected_children {
        assert!(
            kids.contains(expected),
            "missing child after archetype move: {expected:?}"
        );
    }
}

#[test]
fn despawn_recursive_fires_on_remove_hooks_for_all() {
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicU32, Ordering};

    use crate::world::ComponentHook;
    use acacia_core::ComponentTypeId;

    #[derive(Debug, Clone, Copy, PartialEq, crate::Component)]
    struct Marker(u32);

    let mut world = setup_world();
    world.register_component::<Marker>("Marker");

    let marker_tid = ComponentTypeId::of::<Marker>();
    let counter = Arc::new(AtomicU32::new(0));

    let cc = counter.clone();
    world.on_remove(
        marker_tid,
        ComponentHook {
            label: "count_recursive",
            callback: Arc::new(move |_w, _e| {
                cc.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let grandparent = world.spawn();
    let parent_a = world.spawn();
    let child_a1 = world.spawn();
    let child_a2 = world.spawn();

    world.add_component(grandparent, Marker(0));
    world.add_component(parent_a, Marker(1));
    world.add_component(child_a1, Marker(2));
    world.add_component(child_a2, Marker(3));

    world.set_parent(parent_a, grandparent);
    world.set_parent(child_a1, parent_a);
    world.set_parent(child_a2, parent_a);

    world.despawn_recursive(grandparent);

    assert_eq!(
        counter.load(Ordering::SeqCst),
        4,
        "on_remove hook should fire for all 4 entities in the subtree"
    );
}

#[test]
fn collect_descendants_empty() {
    let mut world = setup_world();
    let entity = world.spawn();
    let desc = world.collect_descendants(entity);
    assert!(desc.is_empty());
}

#[test]
fn collect_descendants_flat() {
    let mut world = setup_world();
    let parent = world.spawn();
    let c1 = world.spawn();
    let c2 = world.spawn();
    world.set_parent(c1, parent);
    world.set_parent(c2, parent);

    let desc = world.collect_descendants(parent);
    assert_eq!(desc.len(), 2);
    assert!(desc.contains(&c1));
    assert!(desc.contains(&c2));
}

#[test]
fn collect_descendants_deep() {
    let mut world = setup_world();
    let root = world.spawn();
    let mid = world.spawn();
    let leaf = world.spawn();
    world.set_parent(mid, root);
    world.set_parent(leaf, mid);

    let desc = world.collect_descendants(root);
    assert_eq!(desc.len(), 2);
    // Depth-first: mid comes before leaf.
    assert_eq!(desc[0], mid);
    assert_eq!(desc[1], leaf);
}

#[test]
fn collect_descendants_dead_entity() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.despawn(entity);
    let desc = world.collect_descendants(entity);
    assert!(desc.is_empty());
}

#[test]
fn malformed_cycle_is_bounded_across_hierarchy_operations() {
    let mut world = setup_world();
    world.register_component::<Disabled>("Disabled");

    let first = world.spawn();
    let second = world.spawn();
    let outsider = world.spawn();
    world.add_component(first, Parent(second));
    world.add_component(second, Parent(first));
    world.add_component(first, Children(smallvec::smallvec![second]));
    world.add_component(second, Children(smallvec::smallvec![first]));

    assert_eq!(
        world.validate_parent_assignment(outsider, first),
        Err(SetParentError::Cycle)
    );
    assert_eq!(world.collect_descendants(first), vec![second]);

    world.set_active(first, false);
    assert!(world.get::<Disabled>(first).is_some());
    assert!(!world.is_disabled_by_parent(first));
    assert!(world.is_disabled_by_parent(second));
    world.set_active(first, true);
    assert!(!world.is_disabled_by_parent(second));

    let cloned = world.clone_entity_recursive(first, None).unwrap();
    assert_eq!(world.collect_descendants(cloned).len(), 1);
    assert_eq!(world.alive_count(), 5);

    world.despawn_recursive(first);
    assert!(!world.is_alive(first));
    assert!(!world.is_alive(second));
    assert!(world.is_alive(outsider));

    world.despawn_recursive(cloned);
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn deep_hierarchy_operations_are_stack_safe() {
    const ENTITY_COUNT: usize = 4_096;

    let mut world = setup_world();
    world.register_component::<Disabled>("Disabled");
    let entities = build_chain(&mut world, ENTITY_COUNT);
    let root = entities[0];
    let leaf = entities[ENTITY_COUNT - 1];

    let descendants = world.collect_descendants(root);
    assert_eq!(descendants.len(), ENTITY_COUNT - 1);
    assert_eq!(descendants.last(), Some(&leaf));

    world.set_active(root, false);
    assert!(world.is_disabled_by_parent(leaf));
    world.set_active(root, true);
    assert!(!world.is_disabled_by_parent(leaf));

    let cloned = world.clone_entity_recursive(root, None).unwrap();
    assert_eq!(world.collect_descendants(cloned).len(), ENTITY_COUNT - 1);

    world.despawn_recursive(root);
    assert!(entities.iter().all(|entity| !world.is_alive(*entity)));
    assert_eq!(world.alive_count(), ENTITY_COUNT as u32);

    world.despawn_recursive(cloned);
    assert_eq!(world.alive_count(), 0);
}

#[derive(Debug, Clone, Copy, PartialEq, crate::Component)]
struct Tag(u32);

#[test]
fn clone_recursive_into_roots_at_reserved_entity() {
    let mut world = setup_world();
    world.register_component::<Tag>("Tag");

    // A prototype: root plus one child, each carrying a Tag value.
    let proto = world.spawn();
    world.add_component(proto, Tag(7));
    let proto_child = world.spawn();
    world.add_component(proto_child, Tag(9));
    world.set_parent(proto_child, proto);

    // A reserved id is alive immediately but carries no components yet.
    let reserved = world.reserve_entity();
    assert!(world.is_alive(reserved));
    assert!(world.get_component::<Tag>(reserved).is_none());

    // Cloning the prototype subtree roots at the exact reserved id.
    let rooted = world
        .clone_entity_recursive_into(proto, reserved)
        .expect("clone into reserved root");
    assert_eq!(rooted, reserved);

    // The reserved root now carries the prototype's component...
    assert_eq!(world.get_component::<Tag>(reserved).unwrap().0, 7);
    // ...and the child subtree was rebuilt beneath it as a fresh entity.
    let kids = world.get_component::<Children>(reserved).unwrap().0.clone();
    assert_eq!(kids.len(), 1);
    assert_ne!(kids[0], proto_child, "the child clone is a fresh entity");
    assert_eq!(world.get_component::<Tag>(kids[0]).unwrap().0, 9);

    // The prototype is untouched (independent copy).
    assert_eq!(world.get_component::<Tag>(proto).unwrap().0, 7);
}

#[test]
fn push_delayed_destroy_recursive_despawns_subtree_after_delay() {
    let mut world = setup_world();
    // root -> child -> grandchild
    let subtree = build_chain(&mut world, 3);

    world.push_delayed_destroy_recursive(subtree[0], 0.5);
    world.tick_delayed_destroys(0.25);
    assert!(subtree.iter().all(|&e| world.is_alive(e)), "still pending");
    world.tick_delayed_destroys(0.25);
    assert!(subtree.iter().all(|&e| !world.is_alive(e)), "all gone");
}

#[test]
fn push_delayed_destroy_recursive_on_dead_root_is_noop() {
    let mut world = setup_world();
    let chain = build_chain(&mut world, 2);
    world.despawn(chain[0]);
    world.push_delayed_destroy_recursive(chain[0], 0.5);
    world.tick_delayed_destroys(1.0);
    assert!(world.is_alive(chain[1]), "former child untouched");
}
