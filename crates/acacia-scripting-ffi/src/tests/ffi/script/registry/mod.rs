use acacia_scripting_core::ffi::world_ptr::{self, WorldScope};
use acacia_scripting_core::managed_lifecycle::{
    MANAGED_SCRIPT_STATE_DOMAIN, ManagedLifecycleAccessMode, ManagedLifecycleRegistry,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::{FfiScriptTypeId, StatusCode};

use super::*;

const TYPE_ID: FfiScriptTypeId = FfiScriptTypeId(0x1234);

fn with_registration_world(test: impl FnOnce(&mut WorldScope)) {
    let mut world = acacia_ecs::World::new();
    world_ptr::enter_world(&mut world, |scope| {
        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        let name = b"Game.LifecycleScript";
        assert_eq!(
            unsafe {
                acacia_script_register_type(
                    TYPE_ID,
                    0x4ad7_4f5d_b568_2211,
                    name.as_ptr(),
                    name.len() as i32,
                    CallbackMask::CB_UPDATE,
                )
            },
            StatusCode::Ok
        );
        test(scope);
    })
    .expect("no world is bound");
}

#[test]
fn lifecycle_descriptor_registers_paired_logical_keys() {
    with_registration_world(|scope| {
        let writes = [MANAGED_SCRIPT_STATE_DOMAIN, TYPE_ID.0];
        assert_eq!(
            unsafe {
                acacia_script_set_lifecycle_descriptor(
                    TYPE_ID,
                    CallbackMask::CB_UPDATE,
                    ManagedLifecycleAccessMode::Declared as u8,
                    std::ptr::null(),
                    0,
                    writes.as_ptr(),
                    1,
                )
            },
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            world
                .resource_mut::<ManagedLifecycleRegistry>()
                .commit_registration_set();
            let registry = world.resource::<ManagedLifecycleRegistry>();
            let descriptor = registry
                .descriptor(ScriptTypeId(TYPE_ID.0), CallbackMask::CB_UPDATE)
                .unwrap();
            assert_eq!(
                descriptor.access_mode(),
                ManagedLifecycleAccessMode::Declared
            );
            assert_eq!(descriptor.writes().len(), 1);
            assert_eq!(descriptor.writes()[0].domain(), MANAGED_SCRIPT_STATE_DOMAIN);
            assert_eq!(descriptor.writes()[0].value(), TYPE_ID.0);
        });
    });
}

#[test]
fn lifecycle_descriptor_rejects_unimplemented_callback_and_bad_pairs() {
    with_registration_world(|_| {
        assert_eq!(
            unsafe {
                acacia_script_set_lifecycle_descriptor(
                    TYPE_ID,
                    CallbackMask::CB_START,
                    ManagedLifecycleAccessMode::WorldExclusive as u8,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe {
                acacia_script_set_lifecycle_descriptor(
                    TYPE_ID,
                    CallbackMask::CB_UPDATE,
                    ManagedLifecycleAccessMode::Declared as u8,
                    std::ptr::null(),
                    1,
                    std::ptr::null(),
                    0,
                )
            },
            StatusCode::InvalidArgument
        );
        let writes = [MANAGED_SCRIPT_STATE_DOMAIN, TYPE_ID.0];
        assert_eq!(
            unsafe {
                acacia_script_set_lifecycle_descriptor(
                    TYPE_ID,
                    CallbackMask::CB_UPDATE,
                    ManagedLifecycleAccessMode::WorldExclusive as u8,
                    std::ptr::null(),
                    0,
                    writes.as_ptr(),
                    1,
                )
            },
            StatusCode::InvalidArgument
        );
    });
}
