use acacia_core::Entity;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::access::write_body;

/// Wake a sleeping rigid body. A body that isn't built starts awake.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_wake_up(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = Entity::from(entity);
        write_body(
            entity,
            |_| {},
            move |worlds, id| {
                if let Some(physics) = worlds.get_mut(id) {
                    physics.wake_up(entity);
                }
            },
        )
    })
}
