use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Transform3D {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Camera {
    fov: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { fov: 60.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(dead_code)]
struct Light {
    intensity: f32,
}

/// Component A that requires B (for transitive / cycle tests).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct CompA;

/// Component B that requires C (for transitive tests) or A (for cycle tests).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct CompB;

/// Component C (leaf requirement).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct CompC;

#[derive(Debug, Clone, Copy, PartialEq)]
struct SharedRequired {
    value: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct RequiresSharedA;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct RequiresSharedB;

fn shared_required_default(value: i32) -> DefaultFn {
    Arc::new(move |buf| {
        let val = SharedRequired { value };
        let size = std::mem::size_of::<SharedRequired>();
        unsafe {
            let src = &val as *const SharedRequired as *const u8;
            buf.extend_from_slice(std::slice::from_raw_parts(src, size));
        }
    })
}

/// Set up a world where Camera requires Transform3D with Prevent policy.
fn world_with_camera_requires_transform() -> World {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Camera>("Camera");
    {
        let camera_tid = ComponentTypeId::of::<Camera>();
        let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
        info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Prevent);
    }
    world.component_registry_mut().rebuild_required_by();
    world
}

#[test]
fn resolve_requirements_direct() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();

    world.add_component(e, Camera { fov: 90.0 });

    assert_eq!(
        world.get_component::<Camera>(e),
        Some(&Camera { fov: 90.0 })
    );
    assert_eq!(
        world.get_component::<Transform3D>(e),
        Some(&Transform3D::default())
    );
}

#[test]
fn resolve_requirements_transitive() {
    let mut world = World::new();
    world.register_component::<CompA>("CompA");
    world.register_component::<CompB>("CompB");
    world.register_component::<CompC>("CompC");
    {
        let a_tid = ComponentTypeId::of::<CompA>();
        let info = world.component_registry_mut().get_mut(a_tid).unwrap();
        info.add_required::<CompB>("CompB", RemovalPolicy::Prevent);
    }
    {
        let b_tid = ComponentTypeId::of::<CompB>();
        let info = world.component_registry_mut().get_mut(b_tid).unwrap();
        info.add_required::<CompC>("CompC", RemovalPolicy::Prevent);
    }
    world.component_registry_mut().rebuild_required_by();

    let e = world.spawn();
    world.add_component(e, CompA);

    assert!(world.get_component::<CompA>(e).is_some());
    assert!(world.get_component::<CompB>(e).is_some());
    assert!(world.get_component::<CompC>(e).is_some());
}

#[test]
fn resolve_requirements_already_present() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();

    // Add Transform3D first with specific values.
    let custom_t = Transform3D {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    world.add_component(e, custom_t);

    // Now add Camera: Transform3D should NOT be overwritten.
    world.add_component(e, Camera { fov: 90.0 });

    assert_eq!(world.get_component::<Transform3D>(e), Some(&custom_t));
    assert_eq!(
        world.get_component::<Camera>(e),
        Some(&Camera { fov: 90.0 })
    );
}

#[test]
fn resolve_requirements_cycle() {
    let mut world = World::new();
    world.register_component::<CompA>("CompA");
    world.register_component::<CompB>("CompB");
    {
        let a_tid = ComponentTypeId::of::<CompA>();
        let info = world.component_registry_mut().get_mut(a_tid).unwrap();
        info.add_required::<CompB>("CompB", RemovalPolicy::Prevent);
    }
    {
        let b_tid = ComponentTypeId::of::<CompB>();
        let info = world.component_registry_mut().get_mut(b_tid).unwrap();
        info.add_required::<CompA>("CompA", RemovalPolicy::Prevent);
    }
    world.component_registry_mut().rebuild_required_by();

    let e = world.spawn();
    // This must not infinite-loop.
    world.add_component(e, CompA);

    assert!(world.get_component::<CompA>(e).is_some());
    assert!(world.get_component::<CompB>(e).is_some());
}

#[test]
fn required_defaults_use_the_direct_requirement_edge() {
    let mut world = World::new();
    world.register_component::<SharedRequired>("SharedRequired");
    world.register_component::<RequiresSharedA>("RequiresSharedA");
    world.register_component::<RequiresSharedB>("RequiresSharedB");
    let shared_id = ComponentTypeId::of::<SharedRequired>();
    {
        let a_tid = ComponentTypeId::of::<RequiresSharedA>();
        let info = world.component_registry_mut().get_mut(a_tid).unwrap();
        info.add_required_by_id(
            shared_id,
            "SharedRequired",
            Some(shared_required_default(11)),
            RemovalPolicy::Prevent,
        );
    }
    {
        let b_tid = ComponentTypeId::of::<RequiresSharedB>();
        let info = world.component_registry_mut().get_mut(b_tid).unwrap();
        info.add_required_by_id(
            shared_id,
            "SharedRequired",
            Some(shared_required_default(22)),
            RemovalPolicy::Prevent,
        );
    }
    world.component_registry_mut().rebuild_required_by();

    let a_entity = world.spawn();
    world.add_component(a_entity, RequiresSharedA);
    assert_eq!(
        world.get_component::<SharedRequired>(a_entity),
        Some(&SharedRequired { value: 11 })
    );

    let b_entity = world.spawn();
    world.add_component(b_entity, RequiresSharedB);
    assert_eq!(
        world.get_component::<SharedRequired>(b_entity),
        Some(&SharedRequired { value: 22 })
    );
}

#[test]
fn single_transition_with_requirements() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();

    // Track the archetype before adding.
    let arch_before = world.entities[e.index() as usize].archetype_id;

    world.add_component(e, Camera { fov: 90.0 });

    let arch_after = world.entities[e.index() as usize].archetype_id;

    // The entity should now have exactly Camera and Transform3D.
    assert!(world.get_component::<Camera>(e).is_some());
    assert!(world.get_component::<Transform3D>(e).is_some());

    // Only ONE archetype transition: from empty to {Camera, Transform3D}.
    assert_ne!(arch_before, arch_after);

    let table = world.archetypes.get(arch_after);
    assert_eq!(table.component_types().len(), 2);
}

#[test]
fn removal_guard_prevent() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();
    world.add_component(e, Camera { fov: 90.0 });

    // Transform3D is required by Camera with Prevent policy: removal should fail.
    let removed = world.remove_component::<Transform3D>(e);
    assert!(!removed);

    // Both components should still be present.
    assert!(world.get_component::<Transform3D>(e).is_some());
    assert!(world.get_component::<Camera>(e).is_some());
}

#[test]
fn removal_guard_cascade() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Camera>("Camera");
    {
        let camera_tid = ComponentTypeId::of::<Camera>();
        let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
        info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Cascade);
    }
    world.component_registry_mut().rebuild_required_by();

    let e = world.spawn();
    world.add_component(e, Camera { fov: 90.0 });

    assert!(world.get_component::<Camera>(e).is_some());
    assert!(world.get_component::<Transform3D>(e).is_some());

    // Removing Transform3D should cascade-remove Camera.
    let removed = world.remove_component::<Transform3D>(e);
    assert!(removed);

    assert!(world.get_component::<Transform3D>(e).is_none());
    assert!(world.get_component::<Camera>(e).is_none());
}

#[test]
fn removal_guard_warn() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Camera>("Camera");
    {
        let camera_tid = ComponentTypeId::of::<Camera>();
        let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
        info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Warn);
    }
    world.component_registry_mut().rebuild_required_by();

    let e = world.spawn();
    world.add_component(e, Camera { fov: 90.0 });

    // Removing Transform3D with Warn policy should succeed (just logs).
    let removed = world.remove_component::<Transform3D>(e);
    assert!(removed);

    assert!(world.get_component::<Transform3D>(e).is_none());
    // Camera remains.
    assert!(world.get_component::<Camera>(e).is_some());
}

#[test]
fn add_component_by_id_resolves_requirements() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();
    let camera = Camera { fov: 75.0 };
    let camera_tid = ComponentTypeId::of::<Camera>();

    let result = unsafe {
        world.add_component_by_id(
            e,
            camera_tid,
            &camera as *const Camera as *const u8,
            std::mem::size_of::<Camera>(),
        )
    };
    assert!(result.is_ok());

    assert_eq!(
        world.get_component::<Camera>(e),
        Some(&Camera { fov: 75.0 })
    );
    assert_eq!(
        world.get_component::<Transform3D>(e),
        Some(&Transform3D::default())
    );
}

#[test]
fn hooks_fire_on_add() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let counter = Arc::new(AtomicU32::new(0));
    let counter_clone = counter.clone();

    let pos_tid = ComponentTypeId::of::<Position>();
    world.on_add(
        pos_tid,
        ComponentHook {
            label: "test_add",
            callback: Arc::new(move |_world, _entity| {
                counter_clone.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );

    assert_eq!(counter.load(Ordering::SeqCst), 1);
}

#[test]
fn hooks_fire_on_remove() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let counter = Arc::new(AtomicU32::new(0));
    let counter_clone = counter.clone();

    let pos_tid = ComponentTypeId::of::<Position>();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "test_remove",
            callback: Arc::new(move |_world, _entity| {
                counter_clone.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );

    let removed = world.remove_component::<Position>(e);
    assert!(removed);

    assert_eq!(counter.load(Ordering::SeqCst), 1);
}
