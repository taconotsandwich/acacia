//! Native fixtures for the managed physics tests. A script only reaches the
//! colliders and joints a scene gives it, so these put them on an entity of
//! the installed test world directly.

use acacia_core::Entity;
use acacia_ecs::{Component, World};
use acacia_physics_core::engine::break_joint;
use acacia_physics2d::{CharacterController2D, Collider2D, Joint2D, PrevWorldTransform2D, Rigidbody2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

fn register_components(world: &mut World) {
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<PrevWorldTransform2D>("PrevWorldTransform2D");
    world.register_component::<Joint2D>("Joint2D");
    world.register_component::<CharacterController2D>("CharacterController2D");
}

fn in_test_world(write: impl FnOnce(&mut World) -> StatusCode) -> StatusCode {
    with_world_mut(write).unwrap_or_else(|| {
        set_last_error("no test world pointer set");
        StatusCode::InternalError
    })
}

/// Give the live `entity` a default `T`, refusing one that already has a `T`.
fn attach<T: Component + Default>(entity: FfiEntity, name: &str) -> StatusCode {
    in_test_world(|world| {
        register_components(world);
        let entity = Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<T>(entity).is_some() {
            set_last_error(&format!("entity already has a {name}"));
            return StatusCode::InvalidArgument;
        }
        world.add_component(entity, T::default());
        StatusCode::Ok
    })
}

/// Register physics components in a world installed by the native test fixture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_test_world_register_components() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        in_test_world(|world| {
            register_components(world);
            StatusCode::Ok
        })
    })
}

/// Give `entity` a default `Collider2D` in the installed test world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_test_world_attach_collider(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| attach::<Collider2D>(entity, "Collider2D"))
}

/// Give `entity` a default `Joint2D` in the installed test world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_test_world_attach_joint(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| attach::<Joint2D>(entity, "Joint2D"))
}

/// Break the `Joint2D` of `entity` as the physics step does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_test_world_break_joint(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        in_test_world(|world| match world.get_component_mut::<Joint2D>(Entity::from(entity)) {
            Some(mut joint) => {
                break_joint(&mut joint);
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Joint2D");
                StatusCode::ComponentNotFound
            }
        })
    })
}
