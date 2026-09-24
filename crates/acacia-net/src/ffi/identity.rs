use acacia_scripting_core::{
    error_buffer::set_last_error,
    ffi::access::{ffi_entity, read_world, write_world},
    script_commands::is_deferred,
    FfiEntity, StatusCode,
};

use crate::core::net::ConnectionId;
use crate::replication::{
    disconnect_network_peer, network_entity, network_identity, set_network_owner, NetworkEntityId,
    NetworkIdentityError, NetworkScriptCommands,
};

use super::common::{status_invalid, status_ok, write_out};
use super::net_status;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfiNetworkIdentity {
    pub network_id: u64,
    pub owner: u64,
}

#[no_mangle]
pub extern "C" fn acacia_net_peer_ready(peer: u64) -> u8 {
    read_world(|world| {
        u8::from(
            world
                .get_resource::<crate::replication::ReplicationBridgeSession>()
                .is_some_and(|bridge| {
                    world
                        .get_resource::<crate::replication::EcsIrReplicationStatus>()
                        .is_some_and(|status| {
                            status.current_peer_ready(&bridge, ConnectionId(peer))
                        })
                }),
        )
    })
    .unwrap_or(0)
}

/// Resolve a live replicated entity; a zero result means no unambiguous active mapping exists.
///
/// # Safety
/// `out_entity` must be aligned and writable for one entity. It is not retained.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_entity_find(id: u64, out_entity: *mut FfiEntity) -> u32 {
    if out_entity.is_null() {
        return status_invalid("out_entity is null");
    }
    let Some(id) = NetworkEntityId::new(id) else {
        return status_invalid("network entity id is zero");
    };
    let Some(entity) = read_world(|world| network_entity(world, id)) else {
        set_last_error("world is unavailable");
        return net_status::WorldUnavailable;
    };
    // SAFETY: The caller provides one writable entity; null was rejected above.
    unsafe { write_out(out_entity, entity.map_or(FfiEntity(0), ffi_entity)) };
    status_ok()
}

/// Read the current world identity. A zero network id means the live entity is not replicated.
///
/// # Safety
/// `out_identity` must be aligned and writable for one record. It is out-only and is not retained.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_entity_identity(
    entity: FfiEntity,
    out_identity: *mut FfiNetworkIdentity,
) -> u32 {
    if out_identity.is_null() {
        return status_invalid("out_identity is null");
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
                    network_id: identity.network_id.get(),
                    owner: identity.owner.map_or(0, |owner| owner.0),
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
            // SAFETY: The caller provides an aligned, writable record; null was rejected above.
            unsafe {
                write_out(out_identity, identity);
            }
            status_ok()
        }
        Err(code) => code,
    }
}

#[no_mangle]
pub extern "C" fn acacia_net_entity_set_owner(entity: FfiEntity, owner: u64) -> u32 {
    let owner = (owner != 0).then_some(ConnectionId(owner));
    let result = if is_deferred() {
        read_world(|world| {
            let generation = crate::replication::identity::validate_world_owner_change(
                world,
                entity.into(),
                owner,
            )?;
            world
                .get_resource::<NetworkScriptCommands>()
                .ok_or(NetworkIdentityError::CommandsUnavailable)?
                .set_owner(entity.into(), owner, generation)
        })
    } else {
        write_world(|world| set_network_owner(world, entity.into(), owner))
    };
    identity_status(result)
}

/// Disconnect one client on the authority. Inside a script callback the disconnect is queued and
/// applies only when the callback commits; otherwise it applies immediately. A peer that is not
/// connected is ignored.
#[no_mangle]
pub extern "C" fn acacia_net_peer_disconnect(peer: u64) -> u32 {
    if peer == 0 {
        return status_invalid("peer connection id is zero");
    }
    let peer = ConnectionId(peer);
    let result = if is_deferred() {
        read_world(|world| {
            let (generation, connected) =
                crate::replication::identity::validate_world_peer_disconnect(world, peer)?;
            if !connected {
                return Ok(());
            }
            world
                .get_resource::<NetworkScriptCommands>()
                .ok_or(NetworkIdentityError::CommandsUnavailable)?
                .disconnect(peer, generation)
        })
    } else {
        read_world(|world| disconnect_network_peer(world, peer))
    };
    identity_status(result)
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
mod tests {
    use super::*;
    use crate::replication::{
        InboundEntityDomain, NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry,
        NetworkEntityRegistryDomain, ReplicationBridgeRole, ReplicationBridgeSession,
    };
    use acacia_ecs::World;
    use acacia_scripting_core::ffi::{
        access::ffi_entity,
        world_ptr::{clear_world_ptr, set_world_ptr},
    };

    struct WorldBinding;
    impl Drop for WorldBinding {
        fn drop(&mut self) {
            clear_world_ptr();
        }
    }

    #[test]
    fn identity_ffi_reads_live_full_width_ids_and_enforces_authority() {
        let mut world = World::new();
        let entity = world.spawn();
        let reserved = world.spawn();
        let id = NetworkEntityId::new(u64::MAX).unwrap();
        let peer = ConnectionId(1 << 63);
        let mut mappings = NetworkEntityMappings::new();
        mappings
            .insert(peer, id, entity, InboundEntityDomain::EcsIr)
            .unwrap();
        mappings
            .reserve(
                peer,
                NetworkEntityId::new(u64::MAX - 1).unwrap(),
                reserved,
                InboundEntityDomain::EcsIr,
            )
            .unwrap();
        world.insert_resource(mappings);
        assert!(set_world_ptr(&mut world));
        let _binding = WorldBinding;
        let mut snapshot = FfiNetworkIdentity::default();
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
            0
        );
        assert_eq!(snapshot.network_id, u64::MAX);
        let mut resolved = FfiEntity(0);
        assert_eq!(
            unsafe { acacia_net_entity_find(u64::MAX, &mut resolved) },
            0
        );
        assert_eq!(resolved.0, ffi_entity(entity).0);
        assert_eq!(
            unsafe { acacia_net_entity_find(u64::MAX - 1, &mut resolved) },
            0
        );
        assert_eq!(resolved.0, 0);
        assert_eq!(snapshot.owner, 0);
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(reserved), &mut snapshot) },
            0
        );
        assert_eq!(snapshot.network_id, 0);
        assert_eq!(
            acacia_net_entity_set_owner(ffi_entity(entity), peer.0),
            net_status::Conflict
        );

        let bridge = ReplicationBridgeSession::new();
        bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
        bridge.connect_peer(peer).unwrap();
        world.insert_resource(bridge);
        let mut registry = NetworkEntityRegistry::new();
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [entity])
            .unwrap();
        world.insert_resource(registry);
        world.insert_resource(NetworkScriptCommands::default());
        assert_eq!(
            acacia_net_entity_set_owner(ffi_entity(entity), 99),
            net_status::NotConnected
        );
        assert_eq!(acacia_net_entity_set_owner(ffi_entity(entity), peer.0), 0);
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
            0
        );
        assert_eq!(snapshot.owner, peer.0);
        assert_eq!(acacia_net_entity_set_owner(ffi_entity(entity), 0), 0);
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
            0
        );
        assert_eq!(snapshot.owner, 0);
        {
            use acacia_scripting_core::script_commands::{flush_core_commands, DeferredWorldScope};
            let scope = DeferredWorldScope::enter(&mut world);
            assert_eq!(acacia_net_entity_set_owner(ffi_entity(entity), peer.0), 0);
            assert_eq!(
                unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
                0
            );
            assert_eq!(snapshot.owner, 0);
            scope.commit();
            flush_core_commands(&mut world);
            assert_eq!(
                unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
                0
            );
            assert_eq!(snapshot.owner, peer.0);
            {
                let _discarded = DeferredWorldScope::enter(&mut world);
                assert_eq!(acacia_net_entity_set_owner(ffi_entity(entity), 0), 0);
            }
            flush_core_commands(&mut world);
            assert_eq!(
                unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
                0
            );
            assert_eq!(snapshot.owner, peer.0);
        }
        world.despawn(entity);
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(entity), &mut snapshot) },
            StatusCode::EntityDead as u32
        );
        assert_eq!(
            unsafe { acacia_net_entity_identity(ffi_entity(reserved), std::ptr::null_mut()) },
            StatusCode::InvalidArgument as u32
        );
    }

    #[test]
    fn peer_disconnect_ffi_reaches_the_session_only_from_the_authority_on_commit() {
        use acacia_scripting_core::script_commands::{flush_core_commands, DeferredWorldScope};

        fn disconnects(world: &World) -> u64 {
            let net = world.resource::<crate::core::net::NetworkSession>();
            net.owner.pump();
            net.stats().disconnect_commands
        }

        let peer = ConnectionId(1 << 63);
        let mut app = Box::new(acacia_app::App::new());
        app.add_plugin(crate::NetPlugin::new().same_thread());
        app.world.insert_resource(NetworkScriptCommands::default());
        let bridge = app.world.resource::<ReplicationBridgeSession>().clone();
        assert!(set_world_ptr(&mut app.world));
        let binding = WorldBinding;

        assert_eq!(
            acacia_net_peer_disconnect(0),
            StatusCode::InvalidArgument as u32
        );
        assert_eq!(acacia_net_peer_disconnect(peer.0), net_status::Conflict);
        bridge.transition(ReplicationBridgeRole::Client, 1).unwrap();
        assert_eq!(acacia_net_peer_disconnect(peer.0), net_status::Conflict);
        bridge.transition(ReplicationBridgeRole::Server, 2).unwrap();
        assert_eq!(acacia_net_peer_disconnect(peer.0), 0);
        let scope = DeferredWorldScope::enter(&mut app.world);
        assert_eq!(acacia_net_peer_disconnect(peer.0), 0);
        scope.commit();
        flush_core_commands(&mut app.world);
        assert_eq!(disconnects(&app.world), 0);

        bridge.connect_peer(peer).unwrap();
        {
            let _discarded = DeferredWorldScope::enter(&mut app.world);
            assert_eq!(acacia_net_peer_disconnect(peer.0), 0);
        }
        flush_core_commands(&mut app.world);
        assert_eq!(disconnects(&app.world), 0);
        let scope = DeferredWorldScope::enter(&mut app.world);
        assert_eq!(acacia_net_peer_disconnect(peer.0), 0);
        scope.commit();
        assert_eq!(disconnects(&app.world), 0);
        flush_core_commands(&mut app.world);
        assert_eq!(disconnects(&app.world), 1);

        let scope = DeferredWorldScope::enter(&mut app.world);
        assert_eq!(acacia_net_peer_disconnect(peer.0), 0);
        scope.commit();
        bridge.transition(ReplicationBridgeRole::Server, 3).unwrap();
        bridge.connect_peer(peer).unwrap();
        flush_core_commands(&mut app.world);
        assert_eq!(disconnects(&app.world), 1);
        assert_eq!(acacia_net_peer_disconnect(peer.0), 0);
        assert_eq!(disconnects(&app.world), 2);

        drop(binding);
        app.shutdown().expect("network test app shutdown");
    }
}
