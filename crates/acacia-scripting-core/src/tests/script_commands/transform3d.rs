use super::*;
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};

#[test]
fn flush_set_transform() {
    let mut world = setup();
    world.register_component::<Transform3D>("Transform3D");
    let entity = world.spawn();

    let transform = FfiTransform3D {
        position: crate::types::FfiVec3 { x: 1.0, y: 2.0, z: 3.0 },
        rotation: crate::types::FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: crate::types::FfiVec3 { x: 1.0, y: 1.0, z: 1.0 },
    };
    push_command(CoreCommand::SetTransform { entity, transform });
    flush_core_commands(&mut world);

    let lt = world.get_component::<Transform3D>(entity);
    assert!(lt.is_some(), "Transform3D must exist after flush");
    let lt = lt.unwrap();
    assert_eq!(lt.local_position(), Vector3::new(1.0, 2.0, 3.0));
}

// A test-local marker mirroring NodeDimension's wire codes, read back by an
// installed dimension-lookup hook (avoids a dependency cycle on acacia-node).
#[derive(Clone, Copy)]
struct TestDim(u8);
impl acacia_ecs::Component for TestDim {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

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
        position: crate::types::FfiVec3 { x: 1.0, y: 2.0, z: 3.0 },
        rotation: crate::types::FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: crate::types::FfiVec3 { x: 1.0, y: 1.0, z: 1.0 },
    }
}

/// Defense-in-depth: a SetTransform command targeting a general-marked
/// entity inserts no transform at flush.
#[test]
fn flush_set_transform_on_general_node_inserts_nothing() {
    let mut world = setup();
    insert_flush_dim_hooks(&mut world);
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<TestDim>("TestDimFlush");
    let entity = world.spawn();
    world.add_component(entity, TestDim(acacia_script_fields::node_guard::DIMENSION_GENERAL));

    push_command(CoreCommand::SetTransform {
        entity,
        transform: identity_ffi_transform_3d(),
    });
    flush_core_commands(&mut world);

    assert!(
        world.get_component::<Transform3D>(entity).is_none(),
        "general node must not receive a transform at flush"
    );
}

/// A SetTransform command targeting a 3D-marked entity still inserts.
#[test]
fn flush_set_transform_on_3d_node_inserts() {
    let mut world = setup();
    insert_flush_dim_hooks(&mut world);
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<TestDim>("TestDimFlush");
    let entity = world.spawn();
    world.add_component(entity, TestDim(acacia_script_fields::node_guard::DIMENSION_3D));

    push_command(CoreCommand::SetTransform {
        entity,
        transform: identity_ffi_transform_3d(),
    });
    flush_core_commands(&mut world);

    assert!(world.get_component::<Transform3D>(entity).is_some());
}

/// Defense-in-depth: a SetParent command wiring a dimension-violating edge
/// is dropped at flush -- no parent edge is created.
#[test]
fn flush_set_parent_rejects_mismatched_edge() {
    let mut world = setup();
    insert_flush_dim_hooks(&mut world);
    world.register_component::<TestDim>("TestDimFlush");
    let parent = world.spawn();
    world.add_component(parent, TestDim(acacia_script_fields::node_guard::DIMENSION_2D));
    let child = world.spawn();
    world.add_component(child, TestDim(acacia_script_fields::node_guard::DIMENSION_3D));

    push_command(CoreCommand::SetParent { child, parent });
    flush_core_commands(&mut world);

    assert!(
        world.get_component::<acacia_ecs::hierarchy::Parent>(child).is_none(),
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

    assert!(world.get_component::<acacia_ecs::hierarchy::Parent>(root).is_none());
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
    world.register_component::<Transform3D>("Transform3D");
    let entity = world.spawn();

    let original = Transform3D::identity()
        .with_local_position(Vector3::ZERO)
        .with_local_rotation(glam::Quat::from_rotation_y(1.0).to_script())
        .with_local_scale(Vector3::new(2.0, 2.0, 2.0));
    world.add_component(entity, original);

    push_command(CoreCommand::SetPosition {
        entity,
        position: [5.0, 6.0, 7.0],
    });
    flush_core_commands(&mut world);

    let lt = world.get_component::<Transform3D>(entity).unwrap();
    assert_eq!(lt.local_position(), Vector3::new(5.0, 6.0, 7.0));
    assert_eq!(lt.local_scale(), Vector3::new(2.0, 2.0, 2.0), "scale must be unchanged");
}

fn posed_world() -> World {
    let mut world = setup();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<acacia_ecs::transform3d::WorldTransform3D>("WorldTransform3D");
    world
}

/// Give `entity` the local pose `local` and a world pose for propagation to
/// fill, as every 3D node carries.
fn add_pose(world: &mut World, entity: Entity, local: Transform3D) {
    world.add_component(entity, local);
    world.add_component(entity, acacia_ecs::transform3d::WorldTransform3D::identity());
}

fn world_position(world: &World, entity: Entity) -> Vec3 {
    world
        .get_component::<acacia_ecs::transform3d::WorldTransform3D>(entity)
        .expect("a propagated world pose")
        .position()
        .to_glam()
}

#[test]
fn flush_reparent_keeping_world_pose_keeps_the_world_position() {
    let mut world = posed_world();
    let parent = world.spawn();
    add_pose(
        &mut world,
        parent,
        Transform3D::identity()
            .with_local_position(Vector3::new(10.0, 0.0, 0.0))
            .with_local_scale(Vector3::splat(2.0)),
    );
    let child = world.spawn();
    add_pose(
        &mut world,
        child,
        Transform3D::identity().with_local_position(Vector3::new(1.0, 2.0, 3.0)),
    );
    world.propagate_transforms_3d();

    push_command(CoreCommand::ReparentKeepingWorldPose {
        child,
        parent: Some(parent),
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);

    assert_eq!(
        world.get_component::<acacia_ecs::hierarchy::Parent>(child).map(|p| p.0),
        Some(parent)
    );
    let local = world.get_component::<Transform3D>(child).expect("local pose");
    assert!((local.local_position().to_glam() - Vec3::new(-4.5, 1.0, 1.5)).length() < 1e-5);
    assert!((world_position(&world, child) - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-5);
}

#[test]
fn flush_reparent_keeping_world_pose_to_no_parent_makes_the_world_pose_local() {
    let mut world = posed_world();
    let parent = world.spawn();
    add_pose(
        &mut world,
        parent,
        Transform3D::identity().with_local_position(Vector3::new(0.0, 5.0, 0.0)),
    );
    let child = world.spawn();
    add_pose(
        &mut world,
        child,
        Transform3D::identity().with_local_position(Vector3::new(1.0, 0.0, 0.0)),
    );
    world.set_parent(child, parent);
    world.propagate_transforms_3d();

    push_command(CoreCommand::ReparentKeepingWorldPose { child, parent: None });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);

    assert!(world.get_component::<acacia_ecs::hierarchy::Parent>(child).is_none());
    let local = world.get_component::<Transform3D>(child).expect("local pose");
    assert!((local.local_position().to_glam() - Vec3::new(1.0, 5.0, 0.0)).length() < 1e-5);
}

#[test]
fn flush_reparent_keeping_world_pose_refuses_a_mismatched_edge() {
    let mut world = posed_world();
    insert_flush_dim_hooks(&mut world);
    world.register_component::<TestDim>("TestDimFlush");
    let parent = world.spawn();
    world.add_component(parent, TestDim(acacia_script_fields::node_guard::DIMENSION_2D));
    let child = world.spawn();
    world.add_component(child, TestDim(acacia_script_fields::node_guard::DIMENSION_3D));

    push_command(CoreCommand::ReparentKeepingWorldPose {
        child,
        parent: Some(parent),
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::DimensionMismatch);
    assert!(world.get_component::<acacia_ecs::hierarchy::Parent>(child).is_none());
}

#[test]
fn flush_teleport_transform_sets_the_local_pose() {
    let mut world = posed_world();
    let entity = world.spawn();
    add_pose(&mut world, entity, Transform3D::identity());
    let pose = Transform3D::identity()
        .with_local_position(Vector3::new(4.0, 5.0, 6.0))
        .with_local_rotation(Quat::from_rotation_y(0.5).to_script());

    push_command(CoreCommand::TeleportTransform {
        entity,
        transform: pose,
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);

    assert_eq!(
        world.get_component::<Transform3D>(entity).map(|local| *local),
        Some(pose)
    );
    assert!((world_position(&world, entity) - Vec3::new(4.0, 5.0, 6.0)).length() < 1e-5);
}
