use super::*;
use acacia_core::Vector2;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_ecs::{Children, WorldTransform3D};
use acacia_node::NodeDimension;
use acacia_script_cs::systems::script_late_update;
use glam::{Quat, Vec2, Vec3};

/// A callback reads the world poses its own earlier writes and reparents
/// produce, a later phase of the frame reads the same poses, and a node the
/// callback creates or clones at a pose under a parent lands at that pose.
#[test]
fn a_callback_reads_and_places_world_poses_through_its_own_writes() {
    let (assembly, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly);
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly);
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(&assembly)));
    acacia_node::ensure_node_runtime(&mut world);
    let helper = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    // SAFETY: `CreateWorldPoseProbe` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly, helper, "CreateWorldPoseProbe") }.unwrap();
    // SAFETY: `ReadWorldPoseProbe` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, and the shared runtime stays loaded.
    let read: unsafe extern "C" fn(*mut f32, i32) -> i32 =
        unsafe { runtime.get_function_pointer(&assembly, helper, "ReadWorldPoseProbe") }.unwrap();
    // SAFETY: `ReadLateWorldPoseProbe` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, and the shared runtime stays loaded.
    let read_late: unsafe extern "C" fn(*mut f32, i32) -> i32 =
        unsafe { runtime.get_function_pointer(&assembly, helper, "ReadLateWorldPoseProbe") }.unwrap();

    let node_3d = |world: &mut World, position: Vec3| {
        let node = acacia_node::create_node(world, NodeDimension::D3);
        world.add_component(node, Transform3D::default().with_local_position(position.to_script()));
        node
    };
    let holder = node_3d(&mut world, Vec3::new(100.0, 0.0, 0.0));
    let entity = node_3d(&mut world, Vec3::ZERO);
    let child = node_3d(&mut world, Vec3::X);
    let template_3d = node_3d(&mut world, Vec3::new(0.0, 10.0, 0.0));
    world.set_parent(entity, holder);
    world.set_parent(child, entity);
    let template_2d = acacia_node::create_node(&mut world, NodeDimension::D2);
    let parent_2d = acacia_node::create_node(&mut world, NodeDimension::D2);
    world.add_component(
        parent_2d,
        Transform2D::identity()
            .with_local_position(Vector2::new(100.0, 0.0))
            .with_local_scale(Vector2::splat(2.0)),
    );
    for (node, name) in [
        (template_3d, "Template 3D"),
        (template_2d, "Template 2D"),
        (parent_2d, "Parent 2D"),
    ] {
        world.add_component(node, acacia_ecs::Name(name.into()));
    }
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();

    let handle = create();
    assert_ne!(handle, 0);
    let tid = managed_script_type_id("ScriptTestAssembly.WorldPoseProbeScript");
    let mask = CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE);
    register_script_type(&mut world, tid, "WorldPoseProbeScript", mask);
    attach_script_slot(&mut world, entity, tid, handle, mask, true, true);
    bind_script_attachments(&mut world, [(entity, tid)]);

    script_update(&mut world, 0.016);

    let mut observed = [0.0f32; 9];
    // SAFETY: `read` was resolved above with its exact signature and writes at
    // most `observed.len()` floats to `observed`, which outlives the call.
    let count = unsafe { read(observed.as_mut_ptr(), observed.len() as i32) };
    assert_eq!(count, 9, "the callback must finish");
    assert_eq!(observed[..3], [3.0, 4.0, 5.0], "own world position after writing it");
    assert_eq!(
        observed[3..6],
        [4.0, 4.0, 5.0],
        "a child's world position after its parent moved"
    );
    assert_eq!(
        observed[6..],
        [3.0, 14.0, 5.0],
        "world position after a reparent that kept the local pose"
    );

    script_late_update(&mut world, 0.016);

    let mut late = [0.0f32; 12];
    // SAFETY: `read_late` was resolved above with its exact signature and writes
    // at most `late.len()` floats to `late`, which outlives the call.
    let count = unsafe { read_late(late.as_mut_ptr(), late.len() as i32) };
    assert_eq!(count, 12, "the late update must finish");
    assert_eq!(
        late[..9],
        observed,
        "the late update must read the poses the update left, before propagation"
    );
    assert_eq!(late[9..], [7.0, 8.0, 0.0], "a 2D node placed in the update");

    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
    let children = world.get_component::<Children>(entity).unwrap().0.clone();
    let [first, clone_3d, created_3d, last] = children[..] else {
        panic!("the probe must have four children, got {children:?}");
    };
    assert_eq!((first, last), (child, template_3d));
    for (what, node) in [("cloned", clone_3d), ("created", created_3d)] {
        let pose = world.get_component::<WorldTransform3D>(node).unwrap();
        assert!(
            pose.position().to_glam().abs_diff_eq(Vec3::new(7.0, 8.0, 9.0), 1e-4)
                && pose.rotation().to_glam().abs_diff_eq(Quat::IDENTITY, 1e-5)
                && pose.scale().to_glam().abs_diff_eq(Vec3::new(2.0, 3.0, 4.0), 1e-5),
            "the {what} 3D node must land at its pose, got {pose:?}"
        );
    }
    let children = world.get_component::<Children>(parent_2d).unwrap().0.clone();
    let [clone_2d, created_2d] = children[..] else {
        panic!("the 2D parent must have two children, got {children:?}");
    };
    for (what, node) in [("cloned", clone_2d), ("created", created_2d)] {
        let pose = world.get_component::<WorldTransform2D>(node).unwrap();
        assert!(
            pose.position().to_glam().abs_diff_eq(Vec2::new(7.0, 8.0), 1e-4)
                && (pose.rotation() - 0.5).abs() < 1e-5
                && pose.scale().to_glam().abs_diff_eq(Vec2::new(2.0, 3.0), 1e-5),
            "the {what} 2D node must land at its pose, got {pose:?}"
        );
    }
}
