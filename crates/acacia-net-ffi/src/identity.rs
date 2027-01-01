use acacia_ffi_abi::{ArgError, Out};
use acacia_net::engine;
use acacia_net::engine::{connection_id, connection_id_raw};
use acacia_net::replication::{
    NetworkEntityId, NetworkIdentityError, disconnect_network_peer, network_entity, network_identity, set_network_owner,
};
use acacia_scripting_core::{
    FfiEntity, StatusCode,
    error_buffer::set_last_error,
    ffi::access::{ffi_entity, read_world, write_world},
    script_commands::is_deferred,
};

use super::net_status;
use super::support::{bad_arg, status_invalid, status_ok};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfiNetworkIdentity {
    pub network_id: u64,
    pub owner: u64,
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_peer_ready(peer: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        read_world(|world| u8::from(engine::replication_peer_ready(world, connection_id(peer)))).unwrap_or(0)
    })
}

/// Resolve a live replicated entity; a zero result means no unambiguous active mapping exists.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_entity_find(id: u64, out_entity: Out<'_, FfiEntity>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_entity.is_null() {
                return bad_arg("out_entity", ArgError::Null { len: None });
            }
            let Some(id) = NetworkEntityId::new(id) else {
                return status_invalid("network entity id is zero");
            };
            let Some(entity) = read_world(|world| network_entity(world, id)) else {
                set_last_error("world is unavailable");
                return net_status::WorldUnavailable;
            };
            out_entity.write(entity.map_or(FfiEntity(0), ffi_entity));
            status_ok()
        },
    )
}

/// Read the current world identity. A zero network id means the live entity is not replicated.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_entity_identity(entity: FfiEntity, out_identity: Out<'_, FfiNetworkIdentity>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_identity.is_null() {
                return bad_arg("out_identity", ArgError::Null { len: None });
            }
            let result = read_world(|world| {
                let entity = entity.into();
                if !world.is_alive(entity) {
                    set_last_error("entity is not alive");
                    return Err(StatusCode::EntityDead as u32);
                }
                Ok(
                    network_identity(world, entity).map_or(FfiNetworkIdentity::default(), |identity| {
                        FfiNetworkIdentity {
                            network_id: identity.network_id,
                            owner: identity.owner.map_or(0, connection_id_raw),
                        }
                    }),
                )
            })
            .unwrap_or_else(|| {
                set_last_error("world is unavailable");
                Err(net_status::WorldUnavailable)
            });
            match result {
                Ok(identity) => {
                    out_identity.write(identity);
                    status_ok()
                }
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_entity_set_owner(entity: FfiEntity, owner: u64) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let owner = (owner != 0).then_some(connection_id(owner));
            let result = if is_deferred() {
                read_world(|world| engine::defer_network_owner(world, entity.into(), owner))
            } else {
                write_world(|world| set_network_owner(world, entity.into(), owner))
            };
            identity_status(result)
        },
    )
}

/// Disconnect one client on the authority. Inside a script callback the disconnect is queued and
/// applies only when the callback commits; otherwise it applies immediately. A peer that is not
/// connected is ignored.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_peer_disconnect(peer: u64) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if peer == 0 {
                return status_invalid("peer connection id is zero");
            }
            let peer = connection_id(peer);
            let result = if is_deferred() {
                read_world(|world| engine::defer_network_peer_disconnect(world, peer))
            } else {
                read_world(|world| disconnect_network_peer(world, peer))
            };
            identity_status(result)
        },
    )
}

fn identity_status(result: Option<Result<(), NetworkIdentityError>>) -> u32 {
    result
        .map(|result| match result {
            Ok(()) => status_ok(),
            Err(error) => {
                set_last_error(&error.to_string());
                match error {
                    NetworkIdentityError::EntityDead => StatusCode::EntityDead as u32,
                    NetworkIdentityError::NotAuthority => net_status::Conflict,
                    NetworkIdentityError::OwnerNotConnected => net_status::NotConnected,
                    NetworkIdentityError::CommandsUnavailable => net_status::WorldUnavailable,
                }
            }
        })
        .unwrap_or_else(|| {
            set_last_error("world is unavailable");
            net_status::WorldUnavailable
        })
}

#[cfg(test)]
#[path = "tests/identity/mod.rs"]
mod tests;
