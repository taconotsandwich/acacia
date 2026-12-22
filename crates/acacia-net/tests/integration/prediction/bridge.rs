//! Prediction reconciles from the state that replication applied.

use acacia_core::Entity;
use acacia_ecs::{Component, World};
use acacia_net::Replicated;
use acacia_net::prediction::PredictionReplicationBridge;
use acacia_net::replication::{InboundEntityDomain, NetworkEntityId, NetworkEntityMappings, ReplicationPlugin};
use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct Position {
    xyz: [f32; 3],
}

impl Position {
    fn from_vec(v: Vec3) -> Self {
        Self { xyz: [v.x, v.y, v.z] }
    }
}

/// Tick both apps until a condition holds.
fn pump_until(a: &mut App, b: &mut App, mut cond: impl FnMut(&App, &App) -> bool, max_iters: usize) -> bool {
    for _ in 0..max_iters {
        a.update();
        b.update();
        if cond(a, b) {
            return true;
        }
    }
    false
}

fn build_server_rep_position(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&plugin);
    rep.replicate::<Position>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.world
        .resource::<NetSession>()
        .start_server(addr(port))
        .expect("start server");
    app.run_once();
    app
}

#[test]
fn prediction_bridge_reconciles_from_replication() {
    // We construct a client that:
    //   - has ReplicationPlugin::client installed
    //   - has PredictionPlugin<PlayerState> installed
    //   - has PredictionReplicationBridge<PlayerState> installed
    //
    // The bridge takes the latest applied ReplicationMessage's effect on
    // Position and synthesizes ServerSnapshot<PlayerState> into the
    // prediction inbox. The reconcile system then drains it and snaps the
    // predicted state.

    let fabric = LoopbackFabric::new();
    let mut server = build_server_rep_position(&fabric, 8040);
    // Custom client builder.
    let mut client = {
        let mut app = App::new();
        let plugin = NetPlugin::new()
            .transport(TransportChoice::Loopback {
                fabric: fabric.clone(),
                local: addr(8041),
            })
            .same_thread();
        let rep = ReplicationPlugin::client(&plugin);
        rep.replicate::<Position>();
        // Wire prediction's PredictionInputAck (server -> client) so the
        // bridge has somewhere to pull last_processed_input from. We
        // don't actually emit any from the server in this test — the
        // bridge falls back to InputSeq(0).
        let bridge_predicted_entity = Entity::new(0, 1);
        let bridge = PredictionReplicationBridge::<PlayerState>::new(
            bridge_predicted_entity,
            |world: &World, entity: Entity| -> Option<PlayerState> {
                let pos = world.get_component::<Position>(entity)?;
                Some(PlayerState { x: pos.xyz[0] as i32 })
            },
        );
        let bridge = bridge.register_net(&plugin);
        // Prediction plugin: initial state, an input producer that
        // returns zero, and no server conn (we don't actually send
        // inputs in this test — we only verify reconciliation).
        let pred = PredictionPlugin::<PlayerState>::new(PlayerState { x: 0 }, || PlayerInput { dx: 0 })
            .fixed_dt(1.0 / 50.0)
            .register_net(&plugin);

        app.add_plugin(plugin);
        app.add_plugin(rep);
        app.add_plugin(pred);
        app.add_plugin(bridge);
        app.run_once();
        app
    };

    client.world.resource::<NetSession>().connect(addr(8040)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<NetSession>().connections().is_empty(),
            50
        ),
        "no connection"
    );

    // Bind the authoritative stable identity to the client's predicted entity
    // so the incoming spawn hydrates it instead of allocating another slot.
    let server_entity = server.world.spawn();
    server
        .world
        .insert(server_entity, Position::from_vec(Vec3::new(42.0, 0.0, 0.0)));
    let client_entity = client.world.spawn();
    assert_eq!(client_entity, Entity::new(0, 1));
    let client_peer = client.world.resource::<NetSession>().connections()[0];
    client
        .world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(
            client_peer,
            NetworkEntityId::new(1).unwrap(),
            client_entity,
            InboundEntityDomain::Components,
        )
        .unwrap();

    // Drive ticks. We expect:
    //  1. Replication ships Position(42).
    //  2. The fan-out fires, the bridge extracts PlayerState { x: 42 }.
    //  3. Reconcile sees a ServerSnapshot, snaps predicted state to x=42.
    let observed = pump_until(
        &mut server,
        &mut client,
        |_s, c| {
            c.world
                .get_resource::<PredictedState<PlayerState>>()
                .map(|st| st.current.x == 42)
                .unwrap_or(false)
        },
        50,
    );
    assert!(
        observed,
        "predicted state should have snapped to x=42 via the W6 bridge; got {:?}",
        client
            .world
            .get_resource::<PredictedState<PlayerState>>()
            .as_deref()
            .map(|state| &state.current)
    );

    // Mutate Position on the server and verify the bridge propagates.
    server
        .world
        .insert(server_entity, Position::from_vec(Vec3::new(77.0, 0.0, 0.0)));
    let observed_2 = pump_until(
        &mut server,
        &mut client,
        |_s, c| {
            c.world
                .get_resource::<PredictedState<PlayerState>>()
                .map(|st| st.current.x == 77)
                .unwrap_or(false)
        },
        50,
    );
    assert!(
        observed_2,
        "predicted state should have snapped to x=77 after server mutation; got {:?}",
        client
            .world
            .get_resource::<PredictedState<PlayerState>>()
            .as_deref()
            .map(|state| &state.current)
    );
}
