use super::*;
use alloc::string::ToString;

#[test]
fn despawn_fires_on_remove_hooks() {
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let pos_tid = ComponentTypeId::of::<Position>();
    let counter = Arc::new(AtomicU32::new(0));

    let counter_clone = counter.clone();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "count_remove",
            callback: Arc::new(move |_w, _e| {
                counter_clone.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(e, Position { x: 1.0, y: 2.0, z: 3.0 });

    world.despawn(e);
    assert_eq!(
        counter.load(Ordering::SeqCst),
        1,
        "on_remove hook should fire once during despawn"
    );
}

#[test]
fn despawn_fires_hooks_for_all_components() {
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let pos_tid = ComponentTypeId::of::<Position>();
    let vel_tid = ComponentTypeId::of::<Velocity>();

    let pos_count = Arc::new(AtomicU32::new(0));
    let vel_count = Arc::new(AtomicU32::new(0));

    let pc = pos_count.clone();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "count_pos",
            callback: Arc::new(move |_w, _e| {
                pc.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let vc = vel_count.clone();
    world.on_remove(
        vel_tid,
        ComponentHook {
            label: "count_vel",
            callback: Arc::new(move |_w, _e| {
                vc.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(e, Position { x: 1.0, y: 0.0, z: 0.0 });
    world.add_component(e, Velocity { x: 0.0, y: 1.0, z: 0.0 });

    world.despawn(e);
    assert_eq!(pos_count.load(Ordering::SeqCst), 1, "Position on_remove should fire");
    assert_eq!(vel_count.load(Ordering::SeqCst), 1, "Velocity on_remove should fire");
}

#[test]
fn despawn_hooks_fire_after_data_dropped() {
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let pos_tid = ComponentTypeId::of::<Position>();

    let hook_fired = Arc::new(AtomicU32::new(0));
    let data_was_none = Arc::new(AtomicU32::new(0));

    let fired_clone = hook_fired.clone();
    let none_clone = data_was_none.clone();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "verify_data_gone",
            callback: Arc::new(move |w, e| {
                fired_clone.fetch_add(1, Ordering::SeqCst);
                // The hook fires after swap_remove_row, so the entity's
                // component data should NOT be readable.
                if w.get_component::<Position>(e).is_none() {
                    none_clone.fetch_add(1, Ordering::SeqCst);
                }
            }),
        },
    );

    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 42.0,
            y: 0.0,
            z: 0.0,
        },
    );

    world.despawn(e);
    assert_eq!(
        hook_fired.load(Ordering::SeqCst),
        1,
        "on_remove hook should fire once during despawn"
    );
    assert_eq!(
        data_was_none.load(Ordering::SeqCst),
        1,
        "component data should not be readable after despawn (per spec)"
    );
}

#[test]
fn despawn_no_hooks_for_empty_archetype() {
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let pos_tid = ComponentTypeId::of::<Position>();
    let counter = Arc::new(AtomicU32::new(0));

    let cc = counter.clone();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "should_not_fire",
            callback: Arc::new(move |_w, _e| {
                cc.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    // Spawn an entity with no components and despawn it.
    let e = world.spawn();
    world.despawn(e);
    assert_eq!(
        counter.load(Ordering::SeqCst),
        0,
        "no hooks should fire for entities with no components"
    );
}

// -- snapshot resource cloning tests --

#[derive(Debug, Clone, PartialEq)]
struct GameConfig {
    difficulty: u32,
    name: String,
}
impl Resource for GameConfig {}

// Non-Clone resource to verify snapshot skips it.
struct GpuDevice {
    _handle: u64,
}
impl Resource for GpuDevice {}

#[test]
fn snapshot_skips_all_resources() {
    #[derive(Debug, PartialEq, crate::Component)]
    #[component(clone = never)]
    struct SnapshotLate(u32);

    let mut world = world_with_components();
    world.register_component::<SnapshotLate>("SnapshotLate");
    world.insert_resource(GpuDevice { _handle: 99 });
    world.insert_resource_cloneable(GameConfig {
        difficulty: 3,
        name: "hard".to_string(),
    });

    let mut snap = world.snapshot();
    // Snapshot should not clone any resources, even cloneable ones.
    assert!(snap.get_resource::<GpuDevice>().is_none());
    assert!(snap.get_resource::<GameConfig>().is_none());

    let entity = snap.spawn();
    snap.add_component(entity, SnapshotLate(7));
    assert_eq!(
        snap.get_component::<SnapshotLate>(entity).as_deref(),
        Some(&SnapshotLate(7))
    );
}

// ------------------------------------------------------------------
// Multi-instance component tests
// ------------------------------------------------------------------

#[test]
fn remove_resource_returns_ownership_and_keeps_other_resources() {
    let mut world = World::new();
    world.insert_resource(GameConfig {
        difficulty: 7,
        name: "custom".to_string(),
    });
    world.insert_resource(GpuDevice { _handle: 41 });

    let removed = world.remove_resource::<GameConfig>().expect("stored configuration");
    assert_eq!(removed.difficulty, 7);
    assert_eq!(removed.name, "custom");
    assert!(world.get_resource::<GameConfig>().is_none());
    assert_eq!(world.remove_resource::<GameConfig>(), None);
    assert_eq!(world.resource::<GpuDevice>()._handle, 41);

    world.insert_resource(removed);
    assert_eq!(world.resource::<GameConfig>().difficulty, 7);
}
