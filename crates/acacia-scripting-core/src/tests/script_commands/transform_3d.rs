use super::*;

#[test]
fn flush_set_transform() {
    let mut world = setup();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();

    let transform = FfiTransform3D {
        position: crate::types::FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        rotation: crate::types::FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: crate::types::FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    };
    push_command(CoreCommand::SetTransform { entity, transform });
    flush_core_commands(&mut world);

    let lt = world.get_component::<LocalTransform3D>(entity);
    assert!(lt.is_some(), "LocalTransform3D must exist after flush");
    let lt = lt.unwrap();
    assert_eq!(lt.position, glam::Vec3::new(1.0, 2.0, 3.0));
}

// A test-local marker mirroring NodeDimension's wire codes, read back by an
// installed dimension-lookup hook (avoids a dependency cycle on acacia-node).
#[derive(Clone, Copy)]
struct TestDim(u8);
impl acacia_ecs::Component for TestDim {
    fn name() -> &'static str {
        "TestDimFlush"
    }
}

fn insert_flush_dim_hooks(world: &mut World) {
    world.insert_resource(crate::node_guard_tests::test_hooks(|world, entity| {
        if !world.is_alive(entity) {
            return None;
        }
        world.get_component::<TestDim>(entity).map(|d| d.0)
    }));
}

fn identity_ffi_transform_3d() -> FfiTransform3D {
    FfiTransform3D {
        position: crate::types::FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        rotation: crate::types::FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: crate::types::FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    }
}

/// Defense-in-depth: a SetTransform command targeting a general-marked
/// entity inserts no transform at flush.
#[test]
fn flush_set_transform_on_general_node_inserts_nothing() {
    let mut world = setup();
    insert_flush_dim_hooks(&mut world);
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<TestDim>("TestDimFlush");
    let entity = world.spawn();
    world.add_component(
        entity,
        TestDim(acacia_script_fields::node_guard::DIMENSION_GENERAL),
    );

    push_command(CoreCommand::SetTransform {
        entity,
        transform: identity_ffi_transform_3d(),
    });
    flush_core_commands(&mut world);

    assert!(
        world.get_component::<LocalTransform3D>(entity).is_none(),
        "general node must not receive a transform at flush"
    );
}

/// A SetTransform command targeting a 3D-marked entity still inserts.
#[test]
fn flush_set_transform_on_3d_node_inserts() {
    let mut world = setup();
    insert_flush_dim_hooks(&mut world);
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<TestDim>("TestDimFlush");
    let entity = world.spawn();
    world.add_component(
        entity,
        TestDim(acacia_script_fields::node_guard::DIMENSION_3D),
    );

    push_command(CoreCommand::SetTransform {
        entity,
        transform: identity_ffi_transform_3d(),
    });
    flush_core_commands(&mut world);

    assert!(world.get_component::<LocalTransform3D>(entity).is_some());
}

/// Defense-in-depth: a SetParent command wiring a dimension-violating edge
/// is dropped at flush -- no parent edge is created.
#[test]
fn flush_set_parent_rejects_mismatched_edge() {
    let mut world = setup();
    insert_flush_dim_hooks(&mut world);
    world.register_component::<TestDim>("TestDimFlush");
    let parent = world.spawn();
    world.add_component(
        parent,
        TestDim(acacia_script_fields::node_guard::DIMENSION_2D),
    );
    let child = world.spawn();
    world.add_component(
        child,
        TestDim(acacia_script_fields::node_guard::DIMENSION_3D),
    );

    push_command(CoreCommand::SetParent { child, parent });
    flush_core_commands(&mut world);

    assert!(
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(child)
            .is_none(),
        "a dimension-violating edge must not be wired at flush"
    );
}

#[test]
fn flush_set_parent_rejects_cycle() {
    let mut world = setup();
    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);

    push_command(CoreCommand::SetParent {
        child: root,
        parent: child,
    });
    flush_core_commands(&mut world);

    assert!(
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(root)
            .is_none()
    );
    assert_eq!(
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(child)
            .map(|parent| parent.0),
        Some(root)
    );
}

#[test]
fn flush_set_position() {
    let mut world = setup();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();

    let original = LocalTransform3D {
        position: glam::Vec3::ZERO,
        rotation: glam::Quat::from_rotation_y(1.0),
        scale: glam::Vec3::new(2.0, 2.0, 2.0),
    };
    world.add_component(entity, original);

    push_command(CoreCommand::SetPosition {
        entity,
        position: [5.0, 6.0, 7.0],
    });
    flush_core_commands(&mut world);

    let lt = world.get_component::<LocalTransform3D>(entity).unwrap();
    assert_eq!(lt.position, glam::Vec3::new(5.0, 6.0, 7.0));
    assert_eq!(
        lt.scale,
        glam::Vec3::new(2.0, 2.0, 2.0),
        "scale must be unchanged"
    );
}
