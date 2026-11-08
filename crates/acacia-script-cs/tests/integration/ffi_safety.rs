//! FFI safety tests: exercise FFI functions directly against a real World.
//!
//! These tests are pure Rust (no dotnet feature required) and cover the
//! edge-case contract of each exported extern "C" function.

use acacia_ecs::world::World;
use acacia_script_cs::dispatch::ScriptDispatcher;
use acacia_script_cs::ffi::component::{acacia_entity_get_component, acacia_entity_has_component};
use acacia_script_cs::ffi::entity::{acacia_entity_create, acacia_entity_destroy};
use acacia_script_cs::ffi::script::acacia_script_register_type;
use acacia_script_cs::ffi::transform3d::acacia_entity_set_transform_3d;
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::status::StatusCode;
use acacia_script_cs::types::{
    FfiBool, FfiComponentTypeId, FfiEntity, FfiGCHandle, FfiQuat, FfiScriptTypeId, FfiTransform3D,
    FfiVec3,
};

const TEST_LAYOUT_FINGERPRINT: u64 = 0x9a6d_4467_667b_832d;

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    world
}

/// Register a script type twice with the same type_id.
///
/// The ScriptHost uses a HashMap keyed on ScriptTypeId, so a second registration
/// silently overwrites the first. Both calls must return StatusCode::Ok (the
/// operation is idempotent). This test documents and guards that contract.
#[test]
fn component_registration_uniqueness() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let type_id = FfiScriptTypeId(0xCAFE_BABE_1234_5678);
        let name = "MyScript";

        // SAFETY: `acacia_script_register_type` needs `name_len` valid UTF-8 bytes at `name_ptr`
        // and a non-negative `name_len`. `name` is the `&'static str` "MyScript", so its pointer
        // and its 8-byte length satisfy both.
        let status_first = unsafe {
            acacia_script_register_type(
                type_id,
                TEST_LAYOUT_FINGERPRINT,
                name.as_ptr(),
                name.len() as i32,
                0xFF,
            )
        };
        assert_eq!(
            status_first,
            StatusCode::Ok,
            "first registration must succeed",
        );

        // SAFETY: The second registration passes the same `&'static str` "MyScript":
        // `name.as_ptr()` addresses 8 UTF-8 bytes and `name.len()` is that non-negative length, as
        // the register contract requires.
        let status_second = unsafe {
            acacia_script_register_type(
                type_id,
                TEST_LAYOUT_FINGERPRINT,
                name.as_ptr(),
                name.len() as i32,
                0xFF,
            )
        };
        assert_eq!(
            status_second,
            StatusCode::Ok,
            "second registration with same type_id must also succeed (idempotent overwrite)",
        );
    })
    .expect("no world is bound");

    let registered = world
        .get_resource::<acacia_scripting_core::ScriptTypeMap>()
        .map(|m| {
            m.is_registered(acacia_scripting_core::script_host::ScriptTypeId(
                0xCAFE_BABE_1234_5678,
            ))
        })
        .unwrap_or(false);
    assert!(
        registered,
        "type must remain registered after duplicate call"
    );
}

/// Snapshot the ABI layout of every repr(C) type.
///
/// Any change to size or alignment is a breaking ABI change that requires
/// updating the C# interop layer. This snapshot acts as a canary.
#[test]
fn ffi_types_layout_snapshot() {
    let layout: Vec<(&str, usize, usize)> = vec![
        (
            "FfiEntity",
            std::mem::size_of::<FfiEntity>(),
            std::mem::align_of::<FfiEntity>(),
        ),
        (
            "FfiVec3",
            std::mem::size_of::<FfiVec3>(),
            std::mem::align_of::<FfiVec3>(),
        ),
        (
            "FfiQuat",
            std::mem::size_of::<FfiQuat>(),
            std::mem::align_of::<FfiQuat>(),
        ),
        (
            "FfiTransform3D",
            std::mem::size_of::<FfiTransform3D>(),
            std::mem::align_of::<FfiTransform3D>(),
        ),
        (
            "FfiComponentTypeId",
            std::mem::size_of::<FfiComponentTypeId>(),
            std::mem::align_of::<FfiComponentTypeId>(),
        ),
        (
            "FfiScriptTypeId",
            std::mem::size_of::<FfiScriptTypeId>(),
            std::mem::align_of::<FfiScriptTypeId>(),
        ),
        (
            "FfiGCHandle",
            std::mem::size_of::<FfiGCHandle>(),
            std::mem::align_of::<FfiGCHandle>(),
        ),
        (
            "FfiBool",
            std::mem::size_of::<FfiBool>(),
            std::mem::align_of::<FfiBool>(),
        ),
    ];

    insta::assert_debug_snapshot!("ffi_types_layout", layout);
}

/// Pass FfiEntity(0) to acacia_entity_has_component with a valid World.
///
/// Entity index=0, generation=0 is never issued by the World (generation starts
/// at 1 after first spawn/despawn cycle, and a freshly-created World has no
/// living entities). The call must return FfiBool::FALSE without panicking.
#[test]
fn get_component_null_entity() {
    let mut world = setup_world();
    let result = enter_world(&mut world, |_| {
        acacia_entity_has_component(FfiEntity(0), FfiComponentTypeId(0))
    })
    .expect("no world is bound");

    assert_eq!(
        result,
        FfiBool::FALSE,
        "null entity (bits=0) must not be alive -- has_component must return false",
    );
}

/// Spawn an entity, despawn it, then query has_component via FFI.
///
/// The World invalidates the entity handle on despawn. The FFI layer converts
/// FfiEntity back to Entity; the dead generation check must fire and the
/// function must return FfiBool::FALSE without panicking or accessing freed
/// storage.
#[test]
fn get_component_dead_entity() {
    let mut world = setup_world();
    let result = enter_world(&mut world, |_| {
        let ffi_entity = acacia_entity_create();
        assert_ne!(
            ffi_entity,
            FfiEntity(0),
            "spawn must produce a valid entity"
        );

        let status = acacia_entity_destroy(ffi_entity);
        assert_eq!(status, StatusCode::Ok, "despawn must succeed");

        acacia_entity_has_component(ffi_entity, FfiComponentTypeId(0))
    })
    .expect("no world is bound");

    assert_eq!(
        result,
        FfiBool::FALSE,
        "dead entity must return false from has_component",
    );
}

/// Hot-reload with non-serializable script state.
///
/// `full_reload()` handles null/zero-length serialize buffers gracefully:
/// it logs a warning and returns Ok. This test verifies that contract by
/// providing mock callbacks that return an empty serialize buffer.
#[test]
#[cfg(feature = "dotnet")]
fn hot_reload_non_serializable() {
    use acacia_script_cs::hosting::reload::{ReloadCallbacks, full_reload};

    unsafe extern "C" fn mock_prepare() -> i32 {
        0
    }
    unsafe extern "C" fn mock_serialize(buf: *mut *mut u8, len: *mut i32) -> i32 {
        // SAFETY: `full_reload` calls this mock with `&mut buffer_ptr` and `&mut buffer_len`, live
        // `*mut u8` and `i32` locals on its frame, so both writes are aligned and in bounds.
        unsafe {
            *buf = std::ptr::null_mut();
            *len = 0;
        }
        0
    }
    unsafe extern "C" fn mock_complete() -> i32 {
        0
    }
    unsafe extern "C" fn mock_deserialize(_buf: *const u8, _len: i32) -> i32 {
        panic!("deserialize_all should not be called when buffer is empty");
    }
    unsafe extern "C" fn mock_get_mode() -> i32 {
        1
    }
    unsafe extern "C" fn mock_apply_patch(
        _: *const u8,
        _: i32,
        _: *const u8,
        _: i32,
        _: *const u8,
        _: i32,
    ) -> i32 {
        0
    }

    let callbacks = ReloadCallbacks {
        prepare_for_reload: mock_prepare,
        serialize_all: mock_serialize,
        complete_reload: mock_complete,
        deserialize_all: mock_deserialize,
        get_reload_mode: mock_get_mode,
        apply_patch: mock_apply_patch,
    };

    let result = full_reload(&callbacks);
    assert!(
        result.is_ok(),
        "full_reload must succeed with empty serialize buffer: {:?}",
        result
    );
}

/// Spawn an entity, add a component, destroy it, then call get_component.
///
/// After despawning, `acacia_entity_get_component` must detect the dead
/// generation and return `StatusCode::EntityDead` without touching the output
/// buffer or panicking.
#[test]
fn get_component_on_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    // Register LocalTransform3D so the component type is known to the World.
    world.register_component::<acacia_ecs::transform3d::LocalTransform3D>("LocalTransform3D");
    let result = enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_ne!(entity, FfiEntity(0), "spawn must produce a valid entity");

        // Add a LocalTransform3D component via set_transform.
        let transform = FfiTransform3D {
            position: FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        acacia_entity_set_transform_3d(entity, Some(&transform));

        // Destroy the entity.
        let status = acacia_entity_destroy(entity);
        assert_eq!(status, StatusCode::Ok, "despawn must succeed");

        // Attempt to get the component from the dead entity.
        let type_id = FfiComponentTypeId(
            acacia_core::ComponentTypeId::of::<acacia_ecs::transform3d::LocalTransform3D>().0,
        );
        let mut buf = [0u8; 256];
        // SAFETY: `acacia_entity_get_component` requires `out_buf` to have at least `buf_len`
        // writable bytes. `buf` is a live 256-byte stack array and its own length, 256, is the
        // `buf_len` passed.
        unsafe { acacia_entity_get_component(entity, type_id, buf.as_mut_ptr(), buf.len() as u32) }
    })
    .expect("no world is bound");

    assert_eq!(
        result,
        StatusCode::EntityDead,
        "get_component on a dead entity must return EntityDead",
    );
}
