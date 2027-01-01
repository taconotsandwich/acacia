/// A general node has no world pose, so a 2D node moved under one with
/// `ReparentMode.KeepWorldPose` becomes a transform root whose local pose is
/// the world pose it had before.
#[cfg(feature = "dimension-2d")]
#[test]
fn reparent_2d_under_a_general_node_keeps_the_world_pose() {
    use acacia_ecs::hierarchy::Parent;
    use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
    use acacia_node::NodeDimension;
    use acacia_script_cs::ffi::world_ptr::enter_world;
    use acacia_script_cs::types::FfiEntity;
    use acacia_core::Vector2;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);
    // SAFETY: `ReparentKeepingWorldPose` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let reparent: extern "C" fn(u64, u64) -> i32 = unsafe {
        runtime.get_function_pointer(
            &assembly_dll,
            "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
            "ReparentKeepingWorldPose",
        )
    }
    .expect("ReparentKeepingWorldPose must be resolvable");
    // SAFETY: the pointer is the `UnmanagedCallersOnly` export of that name,
    // whose signature this type matches.

    let mut world = World::new();
    // Installs the dimension guard, so the edge check does not depend on which
    // test ran first.
    acacia_node::ensure_node_runtime(&mut world);
    let holder = acacia_node::create_node(&mut world, NodeDimension::D2);
    world.add_component(
        holder,
        Transform2D::identity()
            .with_local_position(Vector2::new(100.0, 0.0))
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::splat(2.0)),
    );
    let node = acacia_node::create_node(&mut world, NodeDimension::D2);
    world.add_component(
        node,
        Transform2D::identity()
            .with_local_position(Vector2::new(5.0, 10.0))
            .with_local_rotation(0.25)
            .with_local_scale(Vector2::ONE),
    );
    world.set_parent(node, holder);
    world.propagate_transforms_2d();
    let before = *world.get_component::<WorldTransform2D>(node).unwrap();
    let general = acacia_node::create_node(&mut world, NodeDimension::General);

    let status = {
        enter_world(&mut world, |_| {
            reparent(FfiEntity::from(node).0, FfiEntity::from(general).0)
        })
        .expect("no world is bound")
    };
    assert_eq!(status, 0, "the reparent must succeed");
    assert_eq!(
        world.get_component::<Parent>(node).map(|parent| parent.0),
        Some(general)
    );
    world.propagate_transforms_2d();
    let local = *world.get_component::<Transform2D>(node).unwrap();
    let after = *world.get_component::<WorldTransform2D>(node).unwrap();
    for (what, pose) in [
        ("local", (local.local_position(), local.local_rotation(), local.local_scale())),
        ("world", (after.position(), after.rotation(), after.scale())),
    ] {
        assert!(
            pose.0.to_glam().abs_diff_eq(before.position().to_glam(), 1e-4)
                && (pose.1 - before.rotation()).abs() < 1e-5
                && pose.2.to_glam().abs_diff_eq(before.scale().to_glam(), 1e-5),
            "{what} pose {pose:?} must equal the world pose before {before:?}"
        );
    }
}
