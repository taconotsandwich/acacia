#![cfg(not(target_arch = "wasm32"))]

use acacia_core::engine::ToGlam;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use acacia_core::{Quaternion, Vector3};
use acacia_ecs::world::World;
use acacia_physics3d::{PhysicsSettings3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_rapier::RapierBackend3D;
use acacia_script_cs::systems::script_update;
use acacia_script_cs::test_harness::{
    CoreClrTestHost, attach_script_slot, install_fixture_world, register_script_type,
};
use acacia_scripting_build::script_test_assembly::{ScriptTestAssemblyPaths, build_script_test_assembly};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_type_map::ScriptTypeMap;

fn staged() -> &'static ScriptTestAssemblyPaths {
    static PATHS: OnceLock<ScriptTestAssemblyPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        acacia_physics3d_ffi::register();
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        build_script_test_assembly(&workspace).expect("stage ScriptTestAssembly")
    })
}

fn host() -> (&'static CoreClrTestHost, PathBuf) {
    let paths = staged();
    let host = CoreClrTestHost::shared(&paths.runtime_config).expect("CoreCLR host init should succeed");
    (host, paths.assembly_dll.clone())
}

#[test]
fn managed_script_lookup_resolves_registered_native_rigidbody3d() {
    let (host, assembly_dll) = host();
    let _serial = host.serial();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: each export is an `[UnmanagedCallersOnly]` method with this exact
    // signature taking only plain values, and the shared runtime stays loaded.
    let reset_fn: extern "C" fn() = unsafe {
        host.runtime()
            .get_function_pointer(&assembly_dll, helper_type, "ResetLookupProbe")
    }
    .expect("ResetLookupProbe must be resolvable");
    // SAFETY: see above.
    let get_flags_fn: extern "C" fn() -> i32 = unsafe {
        host.runtime()
            .get_function_pointer(&assembly_dll, helper_type, "GetLookupProbeFlags")
    }
    .expect("GetLookupProbeFlags must be resolvable");
    // SAFETY: see above.
    let create_target_fn: extern "C" fn() -> u64 = unsafe {
        host.runtime()
            .get_function_pointer(&assembly_dll, helper_type, "CreateLookupTarget")
    }
    .expect("CreateLookupTarget must be resolvable");
    // SAFETY: see above.
    let create_probe_fn: extern "C" fn() -> u64 = unsafe {
        host.runtime()
            .get_function_pointer(&assembly_dll, helper_type, "CreateLookupProbe")
    }
    .expect("CreateLookupProbe must be resolvable");

    let dispatcher = host
        .proxy_dispatcher(&assembly_dll)
        .expect("ProxyDispatchPacket must be resolvable");

    reset_fn();

    let mut world = World::new();
    acacia_physics3d_ffi::register();
    install_fixture_world(&mut world, dispatcher);
    world.register_component::<Rigidbody3D>("Rigidbody3D");

    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.insert(entity, Rigidbody3D::default());

    let target_handle = create_target_fn();
    let probe_handle = create_probe_fn();
    assert_ne!(target_handle, 0);
    assert_ne!(probe_handle, 0);

    let target_type = ScriptTypeId::from_raw_unchecked(120);
    let probe_type = ScriptTypeId::from_raw_unchecked(121);
    register_script_type(&mut world, target_type, "LookupTarget", CallbackMask::ALL);
    register_script_type(&mut world, probe_type, "LookupProbe", CallbackMask::ALL);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(target_type, -10);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(probe_type, 10);

    attach_script_slot(
        &mut world,
        entity,
        target_type,
        target_handle,
        CallbackMask::ALL,
        false,
        true,
    );
    attach_script_slot(
        &mut world,
        entity,
        probe_type,
        probe_handle,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);

    let flags = get_flags_fn();
    assert_eq!(
        flags & 0b0110_1111,
        0b0110_1111,
        "LookupProbe must resolve sibling scripts and the registered native Rigidbody3D; flags={flags:#010b}"
    );
    assert_eq!(
        flags & 0b0001_0000,
        0,
        "Require<LookupTarget>() must not throw; flags={flags:#010b}"
    );
}

#[test]
fn a_managed_script_sets_its_rigidbody_before_the_body_exists() {
    let (host, assembly_dll) = host();
    let _serial = host.serial();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: the export is an `[UnmanagedCallersOnly]` method with this exact
    // signature, and the shared runtime stays loaded.
    let create_probe: extern "C" fn() -> u64 = unsafe {
        host.runtime()
            .get_function_pointer(&assembly_dll, helper_type, "CreateRigidbodyProbe")
    }
    .expect("CreateRigidbodyProbe must be resolvable");
    // SAFETY: see above; it writes at most the given number of floats.
    let result: unsafe extern "C" fn(*mut f32, i32) -> i32 = unsafe {
        host.runtime()
            .get_function_pointer(&assembly_dll, helper_type, "GetRigidbodyProbeResult")
    }
    .expect("GetRigidbodyProbeResult must be resolvable");
    // SAFETY: see above; it writes at most the given number of bytes.
    let error: unsafe extern "C" fn(*mut u8, i32) -> i32 = unsafe {
        host.runtime()
            .get_function_pointer(&assembly_dll, helper_type, "GetRigidbodyProbeError")
    }
    .expect("GetRigidbodyProbeError must be resolvable");
    let dispatcher = host
        .proxy_dispatcher(&assembly_dll)
        .expect("ProxyDispatchPacket must be resolvable");

    let mut world = World::new();
    install_fixture_world(&mut world, dispatcher);
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new())));
    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.insert(entity, Rigidbody3D::default());

    let probe = create_probe();
    assert_ne!(probe, 0);
    let probe_type = ScriptTypeId::from_raw_unchecked(122);
    register_script_type(&mut world, probe_type, "RigidbodyProbe", CallbackMask::ALL);
    attach_script_slot(&mut world, entity, probe_type, probe, CallbackMask::ALL, false, true);
    script_update(&mut world, 0.016);

    let mut values = [f32::NAN; 14];
    // SAFETY: the export writes at most `values.len()` floats into `values`.
    let flags = unsafe { result(values.as_mut_ptr(), values.len() as i32) };
    let mut message = vec![0u8; 1024];
    // SAFETY: the export writes at most `message.len()` bytes into `message`.
    let length = unsafe { error(message.as_mut_ptr(), message.len() as i32) };
    let message = String::from_utf8_lossy(&message[..usize::try_from(length).unwrap_or(0)]);
    assert_eq!(flags, 1, "the probe must finish: {message}");
    assert_eq!(values[..6], [0.0; 6], "no velocity was set before the script ran");
    assert_eq!(values[6..8], [0.5, 0.25], "the script reads back its settings");
    assert_eq!(
        values[8..11],
        [1.0, 2.0, 3.0],
        "the script reads back its linear velocity"
    );
    assert_eq!(
        values[11..],
        [0.0, 4.0, 0.0],
        "the script reads back its angular velocity"
    );

    let rigidbody = *world.get_component::<Rigidbody3D>(entity).unwrap();
    assert_eq!((rigidbody.gravity_scale(), rigidbody.linear_damping()), (0.5, 0.25));
    let global = acacia_ecs::engine::world_transform_3d(
        Vector3::ZERO.to_glam(),
        Quaternion::IDENTITY.to_glam(),
        Vector3::ONE.to_glam(),
    );
    let mut physics = world.resource_mut::<PhysicsWorld3D>();
    assert!(!physics.has_body(entity), "the script ran before the body was built");
    physics.sync_entity(entity, &rigidbody, &global, None, &PhysicsSettings3D::default());
    assert_eq!(physics.linear_velocity(entity), Some(Vector3::new(1.0, 2.0, 3.0)));
    assert_eq!(physics.angular_velocity(entity), Some(Vector3::new(0.0, 4.0, 0.0)));
}
