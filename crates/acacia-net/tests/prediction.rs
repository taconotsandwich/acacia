//! Integration test for the prediction module.
//!
//! Verifies that `PredictionPlugin` composes correctly with `NetPlugin`:
//! resources are installed, systems are registered, and the plugin's
//! per-tick loop runs without panicking.
//!
//! **Wire-level integration is not exercised here**: the W3 loopback
//! transport's `LoopbackTransport::send` requires a populated
//! `local_conn_to_peer` map, which only the *connecting* side has after
//! the handshake. The accepting side can receive but cannot send. The
//! prediction module's per-direction model (client sends inputs, server
//! sends snapshots) exposes this latent core/transport gap for the
//! first time. It is out of scope for W4; the deterministic-reconciliation
//! and snap-and-reapply properties are exercised in the lib's unit tests
//! (`src/prediction/systems.rs`) which inject inbox messages directly
//! via the crate-private `NetInbox::handle()` API.
//!
//! When the loopback transport gains bidirectional support (W5 follow-up
//! on `acacia-net::core::transport::loopback`), the snapshot-receive
//! branch can be exercised here too.

#![cfg(feature = "prediction")]

use std::net::SocketAddr;

use acacia_app::App;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::prediction::{
    InputBuffer, InputEnvelope, Predicted, PredictedState, PredictionConfig, PredictionPlugin,
    PredictionStats, ServerSnapshot,
};
use acacia_net::{ChannelKind, NetInbox, NetMessage, NetPlugin, NetworkSession};
use serde::{Deserialize, Serialize};

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone, PartialEq)]
struct PlayerInput {
    dx: i32,
}

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone, PartialEq)]
struct PlayerState {
    x: i32,
}

impl Predicted for PlayerState {
    type Input = PlayerInput;
    fn apply_input(state: &mut Self, input: &Self::Input, _dt: f32) {
        state.x = state.x.wrapping_add(input.dx);
    }
}

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

#[test]
fn prediction_plugin_installs_resources_and_runs() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();

    let net = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric,
            local: addr(20001),
        })
        .same_thread();

    let pred = PredictionPlugin::<PlayerState>::new(PlayerState { x: 0 }, || PlayerInput { dx: 2 })
        .fixed_dt(1.0 / 50.0)
        .input_channel(ChannelKind::ReliableOrdered)
        .snapshot_channel(ChannelKind::ReliableOrdered)
        .register_net(&net);

    app.add_plugin(net);
    app.add_plugin(pred);

    // Sanity: all prediction resources installed.
    assert!(app
        .world
        .get_resource::<PredictedState<PlayerState>>()
        .is_some());
    assert!(app
        .world
        .get_resource::<InputBuffer<PlayerInput>>()
        .is_some());
    assert!(app.world.get_resource::<PredictionConfig>().is_some());
    assert!(app.world.get_resource::<PredictionStats>().is_some());
    // NetPlugin registered the wire types.
    assert!(app
        .world
        .get_resource::<NetInbox<ServerSnapshot<PlayerState>>>()
        .is_some());
    // Sender for InputEnvelope<PlayerInput> exists.
    assert!(app
        .world
        .get_resource::<acacia_net::Sender<InputEnvelope<PlayerInput>>>()
        .is_some());

    // Drive the schedule with a fixed timestep so FixedUpdate fires.
    let mut fs = acacia_ecs::FixedTimestep::new();
    fs.fixed_delta_secs = 1.0 / 50.0;
    fs.delta_secs = 1.0 / 50.0;
    app.world.insert_resource(fs);

    // Ten fixed ticks. No server_conn set -> no send attempts -> systems
    // happy-path with the producer running every tick.
    for _ in 0..10 {
        app.world
            .resource_mut::<acacia_ecs::FixedTimestep>()
            .delta_secs = 1.0 / 50.0;
        app.update();
    }

    // After 10 ticks of dx=2, predicted state should be 20.
    let st = app
        .world
        .resource::<PredictedState<PlayerState>>()
        .current
        .clone();
    assert_eq!(st.x, 20, "prediction loop should advance state every tick");

    // Buffer should hold 10 inputs (none confirmed because no server).
    assert_eq!(app.world.resource::<InputBuffer<PlayerInput>>().len(), 10);
    assert_eq!(app.world.resource::<PredictionStats>().inputs_produced, 10);

    // NetworkSession resource present (smoke check).
    assert!(app.world.get_resource::<NetworkSession>().is_some());
}
