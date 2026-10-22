use super::*;

#[test]
fn despawn_observer_sees_component_before_removal() {
    use std::sync::Mutex;

    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 77 });

    let captured = Arc::new(Mutex::new(None));
    let cc = captured.clone();
    world.register_despawn_observer(move |w, ent| {
        // The observer must run while the entity's component storage is still
        // intact, so this read must succeed with the live value.
        *cc.lock().unwrap() = Some(w.get_component::<Health>(ent).map(|h| h.hp));
    });

    assert!(world.despawn(e));
    assert!(!world.is_alive(e));
    assert_eq!(*captured.lock().unwrap(), Some(Some(77)));
}

#[test]
fn despawn_observer_fires_for_recursive_subtree() {
    use crate::hierarchy::{Children, Parent};
    use std::sync::Mutex;

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    let root = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();
    world.set_parent(child, root);
    world.set_parent(grandchild, child);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sc = seen.clone();
    world.register_despawn_observer(move |_w, e| sc.lock().unwrap().push(e));

    world.despawn_recursive(root);

    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.len(),
        3,
        "observer must fire for every node in the subtree"
    );
    assert!(seen.contains(&root));
    assert!(seen.contains(&child));
    assert!(seen.contains(&grandchild));
}

#[test]
fn despawn_observer_fires_on_delayed_destroy_tick() {
    use std::sync::Mutex;

    let mut world = World::new();
    let e = world.spawn();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sc = seen.clone();
    world.register_despawn_observer(move |_w, ent| sc.lock().unwrap().push(ent));

    world.push_delayed_destroy(e, 1.0);
    world.tick_delayed_destroys(0.5);
    assert!(world.is_alive(e), "timer has not elapsed yet");
    assert!(
        seen.lock().unwrap().is_empty(),
        "observer must not fire early"
    );

    world.tick_delayed_destroys(0.6);
    assert!(!world.is_alive(e), "timer elapsed, entity despawned");
    assert_eq!(seen.lock().unwrap().as_slice(), &[e]);
}

#[test]
fn despawn_observer_reentrant_despawn_is_safe() {
    use std::sync::Mutex;

    // An observer that synchronously despawns *another* entity must not corrupt
    // the in-progress despawn, and each entity must be observed exactly once.
    let mut world = world_with_components();
    let a = world.spawn();
    world.add_component(a, Health { hp: 1 });
    let b = world.spawn();
    world.add_component(b, Health { hp: 2 });

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sc = seen.clone();
    world.register_despawn_observer(move |w, e| {
        sc.lock().unwrap().push(e);
        if e == a && w.is_alive(b) {
            // Re-enter despawn from within the observer.
            w.despawn(b);
        }
    });

    assert!(world.despawn(a));
    assert!(!world.is_alive(a));
    assert!(
        !world.is_alive(b),
        "linked entity must be despawned re-entrantly"
    );

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "each entity observed exactly once");
    assert!(seen.contains(&a));
    assert!(seen.contains(&b));
}

#[test]
fn despawn_observer_same_entity_reentry_fires_once() {
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let entity = world.spawn();
    world.add_component(entity, Health { hp: 7 });

    let calls = Arc::new(AtomicU32::new(0));
    let captured = calls.clone();
    world.register_despawn_observer(move |world, observed| {
        captured.fetch_add(1, Ordering::SeqCst);
        assert_eq!(observed, entity);
        assert!(world.is_alive(entity));
        assert!(!world.despawn(entity));
    });

    assert!(world.despawn(entity));
    assert!(!world.is_alive(entity));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn clone_observer_fires_with_source_and_cloned() {
    use std::sync::Mutex;

    let mut world = world_with_components();
    let source = world.spawn();
    world.add_component(source, Health { hp: 42 });

    let captured = Arc::new(Mutex::new(None));
    let cc = captured.clone();
    world.register_clone_observer(move |w, src, cloned| {
        // The observer runs after the clone's storage is populated: the cloned
        // component must already be readable here.
        let hp = w.get_component::<Health>(cloned).map(|h| h.hp);
        *cc.lock().unwrap() = Some((src, cloned, hp));
    });

    let component_type_ids = world.cloned_component_type_ids(source);
    let cloned = world.clone_single_entity(source, &component_type_ids);
    let (seen_src, seen_cloned, seen_hp) = captured.lock().unwrap().expect("observer must fire");
    assert_eq!(seen_src, source);
    assert_eq!(seen_cloned, cloned);
    assert_eq!(seen_hp, Some(42));
}

#[test]
fn clone_observer_fires_per_entity_in_recursive_clone() {
    use crate::hierarchy::{Children, Parent};
    use core::sync::atomic::{AtomicUsize, Ordering};

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);

    let count = Arc::new(AtomicUsize::new(0));
    let cc = count.clone();
    world.register_clone_observer(move |_w, _src, _cloned| {
        cc.fetch_add(1, Ordering::SeqCst);
    });

    world
        .clone_entity_recursive(root, None)
        .expect("clone must succeed");
    assert_eq!(
        count.load(Ordering::SeqCst),
        2,
        "observer must fire once for the root and once for the child"
    );
}

#[test]
fn recursive_clone_scope_restores_across_nested_observer_clone() {
    use crate::hierarchy::{Children, Parent};
    use std::sync::Mutex;

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    let outer_root = world.spawn();
    let outer_child = world.spawn();
    world.set_parent(outer_child, outer_root);
    let nested_root = world.spawn();
    let nested_child = world.spawn();
    world.set_parent(nested_child, nested_root);

    let nested_clone = Arc::new(Mutex::new(None));
    let captured_nested_clone = Arc::clone(&nested_clone);
    world.register_clone_observer(move |world, source, cloned| {
        assert_eq!(world.current_recursive_clone_target(source), Some(cloned));
        if source == outer_root {
            assert_eq!(
                world.current_recursive_clone_target(outer_root),
                Some(cloned)
            );
            let nested = world
                .clone_entity_recursive(nested_root, None)
                .expect("nested observer clone must succeed");
            assert_eq!(
                world.current_recursive_clone_target(outer_root),
                Some(cloned),
                "outer scope must be restored after nested clone"
            );
            assert_eq!(world.current_recursive_clone_target(nested_root), None);
            *captured_nested_clone.lock().unwrap() = Some(nested);
        } else if source == nested_root {
            assert_eq!(world.current_recursive_clone_target(outer_root), None);
            assert_eq!(
                world.current_recursive_clone_target(nested_root),
                Some(cloned)
            );
        }
    });

    let outer_clone = world
        .clone_entity_recursive(outer_root, None)
        .expect("outer clone must succeed");
    assert_ne!(outer_clone, outer_root);
    assert!(nested_clone.lock().unwrap().is_some());
    assert_eq!(world.current_recursive_clone_target(outer_root), None);
    assert_eq!(world.current_recursive_clone_target(nested_root), None);
}

#[test]
fn recursive_clone_scope_is_cleared_when_observer_panics() {
    let mut world = World::new();
    let source = world.spawn();
    world.register_clone_observer(move |world, observed, cloned| {
        assert_eq!(observed, source);
        assert_eq!(world.current_recursive_clone_target(source), Some(cloned));
        panic!("forced clone observer panic");
    });

    let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        world.clone_entity_recursive(source, None)
    }));
    assert!(result.is_err());
    assert_eq!(world.current_recursive_clone_target(source), None);
}

#[test]
fn keyed_clone_observer_registration_is_idempotent() {
    use core::sync::atomic::{AtomicUsize, Ordering};

    let mut world = world_with_components();
    let source = world.spawn();
    world.add_component(source, Health { hp: 9 });
    let calls = Arc::new(AtomicUsize::new(0));
    for _ in 0..2 {
        let calls = Arc::clone(&calls);
        world.register_clone_observer_once(ComponentTypeId::of::<Health>(), move |_, _, _| {
            calls.fetch_add(1, Ordering::SeqCst);
        });
    }

    let component_type_ids = world.cloned_component_type_ids(source);
    let _ = world.clone_single_entity(source, &component_type_ids);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn clone_observers_not_carried_by_snapshot() {
    use core::sync::atomic::{AtomicUsize, Ordering};

    // `snapshot()` deep-clones every column, so the entity's component needs
    // clone glue.
    let mut world = World::new();
    world.register_clonable_component::<OwnedData>("OwnedData");
    let source = world.spawn();
    world.add_component(source, OwnedData { values: vec![7] });

    let count = Arc::new(AtomicUsize::new(0));
    let cc = count.clone();
    world.register_clone_observer(move |_w, _src, _cloned| {
        cc.fetch_add(1, Ordering::SeqCst);
    });

    // A snapshot is a fresh world with no runtime wiring: cloning in it must not
    // fire the original world's observer. Entity handles are preserved across a
    // snapshot, so `source` is still valid in `snap`.
    let mut snap = world.snapshot();
    assert!(snap.is_alive(source));
    let component_type_ids = snap.cloned_component_type_ids(source);
    let _ = snap.clone_single_entity(source, &component_type_ids);
    assert_eq!(
        count.load(Ordering::SeqCst),
        0,
        "snapshot clone must not fire the parent world's observer"
    );

    // The original world still fires it.
    let component_type_ids = world.cloned_component_type_ids(source);
    let _ = world.clone_single_entity(source, &component_type_ids);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

/// A heap-owning `Clone` component used to prove that `clone_single_entity`
/// deep-clones (rather than byte-aliasing) columns registered with clone glue.
#[derive(Debug, Clone, PartialEq, crate::Component)]
struct OwnedData {
    values: Vec<u32>,
}

#[test]
fn recursive_clone_blocker_reflects_registered_clone_glue() {
    use crate::hierarchy::RecursiveCloneBlocker;

    let mut world = World::new();
    world.register_component::<OwnedData>("OwnedData");
    let source = world.spawn();
    world.add_component(source, OwnedData { values: vec![1] });

    assert_eq!(
        world.recursive_clone_blocker(source),
        Some(RecursiveCloneBlocker {
            entity: source,
            component_name: "OwnedData",
        })
    );

    let mut clonable_world = World::new();
    clonable_world.register_clonable_component::<OwnedData>("OwnedData");
    let clonable_source = clonable_world.spawn();
    clonable_world.add_component(clonable_source, OwnedData { values: vec![2] });

    assert_eq!(
        clonable_world.recursive_clone_blocker(clonable_source),
        None
    );
}

#[test]
fn recursive_clone_blocker_finds_component_on_nested_child() {
    use crate::hierarchy::{Children, Parent, RecursiveCloneBlocker};

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<OwnedData>("OwnedData");
    let root = world.spawn();
    let child = world.spawn();
    world.add_component(child, OwnedData { values: vec![3] });
    world.set_parent(child, root);

    assert_eq!(
        world.recursive_clone_blocker(root),
        Some(RecursiveCloneBlocker {
            entity: child,
            component_name: "OwnedData",
        })
    );
}

#[test]
fn recursive_clone_uses_preflight_column_plan_when_observer_mutates_source() {
    use crate::hierarchy::{Children, Parent};

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<OwnedData>("OwnedData");
    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);
    assert_eq!(world.recursive_clone_blocker(root), None);

    world.register_clone_observer(move |world, source, _| {
        if source == root {
            world.add_component(child, OwnedData { values: vec![4] });
        }
    });

    let cloned_root = world
        .clone_entity_recursive(root, None)
        .expect("clone must use the precomputed plan");
    let cloned_child = world
        .get_component::<Children>(cloned_root)
        .and_then(|children| children.0.first().copied())
        .expect("clone must retain the planned child");

    assert!(world.get_component::<OwnedData>(child).is_some());
    assert!(world.get_component::<OwnedData>(cloned_child).is_none());
}

#[test]
#[should_panic(
    expected = "cannot clone component 'OwnedData' that is not registered as clonable; register it with World::register_clonable_component"
)]
fn droppable_component_without_clone_glue_panics_on_recursive_clone() {
    let mut world = World::new();
    world.register_component::<OwnedData>("OwnedData");

    let source = world.spawn();
    world.add_component(source, OwnedData { values: vec![1] });

    let _ = world.clone_entity_recursive(source, None);
}

#[test]
fn clonable_component_deep_clones_on_single_entity_clone() {
    let mut world = World::new();
    world.register_clonable_component::<OwnedData>("OwnedData");

    let source = world.spawn();
    world.add_component(
        source,
        OwnedData {
            values: vec![1, 2, 3],
        },
    );

    let component_type_ids = world.cloned_component_type_ids(source);
    let cloned = world.clone_single_entity(source, &component_type_ids);

    // Mutating the source must not touch the clone: the clone owns an
    // independent heap allocation, not an aliased pointer.
    world
        .get_component_mut::<OwnedData>(source)
        .unwrap()
        .values
        .push(4);
    assert_eq!(
        world.get_component::<OwnedData>(cloned).unwrap().values,
        vec![1, 2, 3]
    );

    // Despawning the source must not free the clone's storage (no double-free /
    // use-after-free of an aliased pointer).
    assert!(world.despawn(source));
    assert_eq!(
        world.get_component::<OwnedData>(cloned).unwrap().values,
        vec![1, 2, 3]
    );
    assert!(world.despawn(cloned));
}

/// Helper types for the hook depth test. We need enough distinct component
/// types to chain 9+ hooks before any overwrite short-circuit stops the
/// recursion.
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth0;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth1;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth2;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth3;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth4;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth5;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth6;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth7;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth8;
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Component)]
struct Depth9;

#[test]
#[should_panic(expected = "component hook recursion limit exceeded")]
fn hook_depth_guard() {
    let mut world = World::new();
    world.register_component::<Depth0>("Depth0");
    world.register_component::<Depth1>("Depth1");
    world.register_component::<Depth2>("Depth2");
    world.register_component::<Depth3>("Depth3");
    world.register_component::<Depth4>("Depth4");
    world.register_component::<Depth5>("Depth5");
    world.register_component::<Depth6>("Depth6");
    world.register_component::<Depth7>("Depth7");
    world.register_component::<Depth8>("Depth8");
    world.register_component::<Depth9>("Depth9");

    // Chain: adding Depth0 -> hook adds Depth1 -> hook adds Depth2 -> ...
    // This chain is 10 levels deep, exceeding the limit of 8.
    let d1 = ComponentTypeId::of::<Depth0>();
    let d2 = ComponentTypeId::of::<Depth1>();
    let d3 = ComponentTypeId::of::<Depth2>();
    let d4 = ComponentTypeId::of::<Depth3>();
    let d5 = ComponentTypeId::of::<Depth4>();
    let d6 = ComponentTypeId::of::<Depth5>();
    let d7 = ComponentTypeId::of::<Depth6>();
    let d8 = ComponentTypeId::of::<Depth7>();
    let d9 = ComponentTypeId::of::<Depth8>();

    world.on_add(
        d1,
        ComponentHook {
            label: "d0->d1",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth1);
            }),
        },
    );
    world.on_add(
        d2,
        ComponentHook {
            label: "d1->d2",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth2);
            }),
        },
    );
    world.on_add(
        d3,
        ComponentHook {
            label: "d2->d3",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth3);
            }),
        },
    );
    world.on_add(
        d4,
        ComponentHook {
            label: "d3->d4",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth4);
            }),
        },
    );
    world.on_add(
        d5,
        ComponentHook {
            label: "d4->d5",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth5);
            }),
        },
    );
    world.on_add(
        d6,
        ComponentHook {
            label: "d5->d6",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth6);
            }),
        },
    );
    world.on_add(
        d7,
        ComponentHook {
            label: "d6->d7",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth7);
            }),
        },
    );
    world.on_add(
        d8,
        ComponentHook {
            label: "d7->d8",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth8);
            }),
        },
    );
    world.on_add(
        d9,
        ComponentHook {
            label: "d8->d9",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth9);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(e, Depth0);
}

// -----------------------------------------------------------------------
// Entity destruction lifecycle tests
// -----------------------------------------------------------------------
