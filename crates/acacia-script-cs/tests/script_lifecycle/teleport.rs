use super::*;
use acacia_ecs::{Children, GlobalTransform3D, Parent, TransformMotionResets};

#[test]
fn managed_teleport_refusal_preserves_cache_and_can_retry_next_frame() {
    let (assembly, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly);
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly,
    )));
    let runtime = shared_host().runtime();
    let helper = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    // SAFETY: `CreateTeleportProbe` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly, helper, "CreateTeleportProbe") }.unwrap();
    // SAFETY: `ReadTeleportProbe` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let read: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly, helper, "ReadTeleportProbe") }.unwrap();
    let handle = create();
    assert_ne!(handle, 0);
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    world.propagate_transforms_3d();
    let tid = managed_script_type_id("ScriptTestAssembly.TeleportProbeScript");
    register_script_type(
        &mut world,
        tid,
        "TeleportProbeScript",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    add_script_slot(
        &mut world,
        entity,
        tid,
        handle,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    bind_script_attachments(&mut world, [(entity, tid)]);

    world.begin_transform_motion_frame();
    script_update(&mut world, 0.016);
    assert_eq!(
        read(),
        (1u64 << 32) | (1u64 << 40),
        "actual C# callback saw refusal and retained cached local x0"
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        1.0,
        "ordinary relative write after refusal survives"
    );
    assert_eq!(
        world
            .get_component::<GlobalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        0.0
    );
    assert!(
        world
            .resource::<TransformMotionResets>()
            .get(entity)
            .is_none()
    );

    world.end_transform_motion_frame();
    script_update(&mut world, 0.016);
    assert_eq!(
        read(),
        10 | (2u64 << 40),
        "next callback accepted the retry and read its new cached pose"
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        11.0
    );
    world.propagate_transforms_3d();
    world.begin_transform_motion_frame();
    assert_eq!(
        world
            .resource::<TransformMotionResets>()
            .get(entity)
            .unwrap()
            .w_axis
            .x,
        10.0
    );
    assert_eq!(
        world
            .get_component::<GlobalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        11.0
    );
}
