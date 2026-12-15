use super::{net_status, support::status_invalid};
use crate::core::net::ConnectionId;
use crate::interest::{InterestError, InterestTracker, NetworkInterestExt, NetworkRelevancy};
use acacia_scripting_core::{FfiEntity, StatusCode, error_buffer::set_last_error, ffi::access::write_world};

fn modify(entity: Option<FfiEntity>, operation: impl FnOnce(&mut InterestTracker) -> Result<(), InterestError>) -> u32 {
    write_world(|world| {
        if entity.is_some_and(|entity| !world.is_alive(entity.into())) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead as u32;
        }
        let result = world.network_interest().and_then(operation);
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
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if spatial > 1 {
                return status_invalid("spatial must be zero or one");
            }
            modify(None, |tracker| {
                tracker.set_client_view(
                    ConnectionId(peer),
                    (spatial == 1).then_some((glam::Vec3::new(x, y, z), radius)),
                )
            })
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_interest_track(entity: FfiEntity, x: f32, y: f32, z: f32, visibility: u8) -> u32 {
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let rule = match visibility {
                0 => NetworkRelevancy::Default,
                1 => NetworkRelevancy::AlwaysRelevant,
                2 => NetworkRelevancy::OwnerOnly,
                _ => return status_invalid("unknown network visibility"),
            };
            modify(Some(entity), |tracker| {
                tracker.set_entity_interest(entity.into(), glam::Vec3::new(x, y, z), rule)
            })
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_interest_untrack(entity: FfiEntity) -> u32 {
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            modify(None, |tracker| {
                tracker.untrack_entity(entity.into());
                Ok(())
            })
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_interest_subscribe(peer: u64, entity: FfiEntity, subscribed: u8) -> u32 {
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if subscribed > 1 {
                return status_invalid("subscribed must be zero or one");
            }
            modify(Some(entity), |tracker| {
                tracker.set_subscription(ConnectionId(peer), entity.into(), subscribed == 1)
            })
        },
    )
}
