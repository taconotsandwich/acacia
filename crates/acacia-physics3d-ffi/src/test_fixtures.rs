//! Native fixtures for the managed physics tests. A script only reaches the
//! colliders and joints a scene gives it, so these put them on an entity of
//! the installed test world directly.

use acacia_core::Entity;
use acacia_ecs::{Component, World};
use acacia_physics_core::engine::break_joint;
use acacia_physics3d::{Collider3D, Joint3D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

fn in_test_world(write: impl FnOnce(&mut World) -> StatusCode) -> StatusCode {
    with_world_mut(write).unwrap_or_else(|| {
        set_last_error("no test world pointer set");
        StatusCode::InternalError
    })
}

/// Give the live `entity` a default `T`, refusing one that already has a `T`.
fn attach<T: Component + Default>(entity: FfiEntity, name: &'static str) -> StatusCode {
    in_test_world(|world| {
        world.register_component::<T>(name);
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

/// Give `entity` a default `Collider3D` in the installed test world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_test_world_attach_collider(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| attach::<Collider3D>(entity, "Collider3D"))
}

/// Give `entity` a default `Joint3D` in the installed test world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_test_world_attach_joint(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| attach::<Joint3D>(entity, "Joint3D"))
}

/// Break the `Joint3D` of `entity` as the physics step does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_test_world_break_joint(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        in_test_world(|world| match world.get_component_mut::<Joint3D>(Entity::from(entity)) {
            Some(mut joint) => {
                break_joint(&mut joint);
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Joint3D");
                StatusCode::ComponentNotFound
            }
        })
    })
}
