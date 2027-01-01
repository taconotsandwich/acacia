use acacia_net::engine::connection_id;
use acacia_net::interest::{InterestError, InterestTracker, NetworkVisibility};
use acacia_scripting_core::{FfiEntity, StatusCode, error_buffer::set_last_error, ffi::access::write_world};

use super::{net_status, support::status_invalid};

fn modify(entity: Option<FfiEntity>, operation: impl FnOnce(&mut InterestTracker) -> Result<(), InterestError>) -> u32 {
    write_world(|world| {
        if entity.is_some_and(|entity| !world.is_alive(entity.into())) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead as u32;
        }
        let result = acacia_net::engine::world_interest_tracker(world).and_then(|mut tracker| operation(&mut tracker));
        match result {
            Ok(()) => StatusCode::Ok as u32,
            Err(error) => {
                set_last_error(&error.to_string());
                match error {
                    InterestError::NotAuthority => net_status::Conflict,
                    InterestError::Unavailable => net_status::NetMissing,
                    InterestError::UnknownClient => net_status::NotConnected,
                    InterestError::UnknownEntity => StatusCode::ComponentNotFound as u32,
                    InterestError::InvalidView => StatusCode::InvalidArgument as u32,
                    InterestError::EntityLimit => net_status::Backpressure,
                }
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("world is unavailable");
        net_status::WorldUnavailable
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_interest_view(peer: u64, spatial: u8, x: f32, y: f32, z: f32, radius: f32) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if spatial > 1 {
                return status_invalid("spatial must be zero or one");
            }
            modify(None, |tracker| {
                if spatial == 1 {
                    tracker.set_view(connection_id(peer), Some((glam::Vec3::new(x, y, z), radius)))
                } else {
                    tracker.set_explicit(connection_id(peer))
                }
            })
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_interest_track(entity: FfiEntity, x: f32, y: f32, z: f32, visibility: u8) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let rule = match visibility {
                0 => NetworkVisibility::Spatial,
                1 => NetworkVisibility::Always,
                2 => NetworkVisibility::OwnerOnly,
                _ => return status_invalid("unknown network visibility"),
            };
            modify(Some(entity), |tracker| {
                tracker.track(entity.into(), glam::Vec3::new(x, y, z), rule)
            })
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_interest_untrack(entity: FfiEntity) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            modify(None, |tracker| {
                tracker.untrack(entity.into());
                Ok(())
            })
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_interest_subscribe(peer: u64, entity: FfiEntity, subscribed: u8) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if subscribed > 1 {
                return status_invalid("subscribed must be zero or one");
            }
            modify(Some(entity), |tracker| {
                tracker.subscribe(connection_id(peer), entity.into(), subscribed == 1)
            })
        },
    )
}
