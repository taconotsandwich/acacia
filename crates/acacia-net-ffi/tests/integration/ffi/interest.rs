use acacia_core::Vector3;
use acacia_net::engine::{connection_id, connection_id_raw};
use std::sync::Arc;

use acacia_ecs::{World, WorldAccess};
use acacia_net::SessionRole;
use acacia_net::interest::plugin::net_interest_update;
use acacia_net::interest::{InterestConfig, InterestTracker, NetworkInterest, NetworkVisibility};
use acacia_net_ffi::{acacia_net_interest_subscribe, acacia_net_interest_track, acacia_net_interest_view};
use acacia_script_host::access::{EventAccessRegistry, ResourceAccessRegistry};
use acacia_script_host::ctx::ScriptSeams;
use acacia_scripting_core::ffi::access::ffi_entity;

use super::*;

const PEER: ConnectionId = connection_id(7);

#[test]
fn rust_script_and_managed_abi_control_the_same_interest_tracker() {
    let mut world = World::new();
    let entity = world.spawn();
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(SessionRole::Server, 1).unwrap();
    bridge.connect_peer(PEER).unwrap();
    world.insert_resource(bridge.clone());
    world.insert_resource(InterestTracker::new(InterestConfig::default()));
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<InterestTracker>();
    resources.register::<ReplicationBridgeSession>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    {
        let mut ctx =
            acacia_script_host::engine::new_script_ctx(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.track(entity, Vector3::ZERO, NetworkVisibility::Spatial).unwrap();
        ctx.set_explicit(PEER).unwrap();
    }
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_net_interest_subscribe(connection_id_raw(PEER), ffi_entity(entity), 1),
            0
        );
        scope.with_mut(net_interest_update);
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<InterestTracker>().client_set(PEER).collect::<Vec<_>>(),
                [entity]
            );
        });
        // Updating an existing actor must move its grid entry and change visibility
        // while retaining the explicit subscription created through the Rust host.
        for (visibility, visible) in [(2, false), (1, true), (0, true)] {
            assert_eq!(
                acacia_net_interest_track(ffi_entity(entity), 500.0, 0.0, 0.0, visibility),
                0
            );
            scope.with_mut(|world| {
                net_interest_update(world);
                let tracker = world.resource::<InterestTracker>();
                assert_eq!(tracker.grid().len(), 1);
                assert_eq!(tracker.client_set(PEER).any(|item| item == entity), visible);
            });
        }
        assert_eq!(
            acacia_net_interest_subscribe(connection_id_raw(PEER), ffi_entity(entity), 0),
            0
        );
        assert_eq!(
            acacia_net_interest_view(connection_id_raw(PEER), 1, 0.0, 0.0, 0.0, 25.0),
            0
        );
        scope.with_mut(net_interest_update);
        scope.with_mut(|world| {
            assert_eq!(world.resource::<InterestTracker>().client_set(PEER).count(), 0);
        });
        assert_eq!(
            acacia_net_interest_view(connection_id_raw(PEER), 1, 500.0, 0.0, 0.0, 25.0),
            0
        );
        scope.with_mut(net_interest_update);
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<InterestTracker>().client_set(PEER).collect::<Vec<_>>(),
                [entity]
            );
        });
        assert_eq!(
            acacia_net_interest_track(ffi_entity(entity), f32::INFINITY, 0.0, 0.0, 0),
            acacia_scripting_core::StatusCode::InvalidArgument as u32
        );
        assert_eq!(
            acacia_net_interest_view(connection_id_raw(PEER), 2, 0.0, 0.0, 0.0, 10.0),
            acacia_scripting_core::StatusCode::InvalidArgument as u32
        );
        bridge.transition(SessionRole::Client, 2).unwrap();
        assert_eq!(
            acacia_net_interest_view(connection_id_raw(PEER), 0, 0.0, 0.0, 0.0, 0.0),
            net_status::Conflict
        );
        scope.with_mut(|world| {
            let mut ctx = acacia_script_host::engine::new_script_ctx(
                entity,
                0.0,
                0.0,
                0.0,
                WorldAccess::from_shared(world),
                &seams,
            );
            assert_eq!(ctx.set_explicit(PEER), Err(NetError::Conflict));
        });
    })
    .expect("no world is bound");
}
