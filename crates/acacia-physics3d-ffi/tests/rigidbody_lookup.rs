#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use acacia_ecs::world::World;
use acacia_physics3d::Rigidbody3D;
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
