use super::*;
use crate::MessageTypeId;
use crate::engine::NetMessageEngine;

use crate::prediction::buffer::{InputBuffer, InputFrame};
use crate::prediction::systems::{PredictedState, PredictionConfig, net_reconcile_system};
use crate::replication::applied::AppliedMessage;
use crate::replication::wire::ReplicationMessage;

#[derive(Debug, Clone, PartialEq, acacia_net::core::wire::NetWire)]
struct BridgeInput {
    dx: i32,
}

impl NetMessageEngine for BridgeInput {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test::prediction::bridge", "BridgeInput")
    }
    fn type_name() -> &'static str {
        "BridgeInput"
    }
}

impl NetMessage for BridgeInput {}

#[derive(Debug, Clone, PartialEq, acacia_net::core::wire::NetWire)]
struct BridgeState {
    x: i32,
}

impl NetMessageEngine for BridgeState {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test::prediction::bridge", "BridgeState")
    }
    fn type_name() -> &'static str {
        "BridgeState"
    }
}

impl NetMessage for BridgeState {}

impl Predicted for BridgeState {
    type Input = BridgeInput;
    fn apply_input(state: &mut Self, input: &Self::Input, _dt: f32) {
        state.x = state.x.wrapping_add(input.dx);
    }
}

/// A client app with one predicted input buffered and applied locally,
/// the reconcile system installed, and one replication message applied
/// this frame. The server state the bridge extracts is `server_x`.
fn bridged_client(server_x: i32) -> (App, Entity, StateExtractor<BridgeState>) {
    let mut app = App::new();
    let mut buffer = InputBuffer::<BridgeInput>::with_capacity(8);
    let seq = buffer.next_seq();
    buffer.push(InputFrame {
        seq,
        input: BridgeInput { dx: 5 },
    });
    app.add_resource(buffer);
    app.add_resource(PredictedState::new(BridgeState { x: 5 }));
    app.add_resource(PredictionConfig::new());
    app.add_resource(NetInbox::<ServerSnapshot<BridgeState>>::new());
    app.add_resource(LatestProcessedInput::new());
    let mut applied = ReplicationApplied::new();
    applied.push(AppliedMessage {
        from: ConnectionId(1),
        channel: ChannelKind::ReliableOrdered,
        message: ReplicationMessage {
            tick: 1,
            spawns: Vec::new(),
            despawns: Vec::new(),
            removals: Vec::new(),
            entries: Vec::new(),
        },
    });
    app.add_resource(applied);
    app.schedule
        .add_system(Phase::Update, net_reconcile_system::<BridgeState>);
    let entity = app.world.spawn();
    let extractor: StateExtractor<BridgeState> =
        Arc::new(move |_world: &World, _entity: Entity| Some(BridgeState { x: server_x }));
    (app, entity, extractor)
}

#[test]
fn prediction_input_ack_type_id_is_stable() {
    let a = PredictionInputAck::type_id();
    let b = PredictionInputAck::type_id();
    assert_eq!(a, b);
}

#[test]
fn latest_processed_input_default_is_empty() {
    let stash = LatestProcessedInput::default();
    assert!(stash.seq.is_none());
}

#[test]
fn first_input_is_replayed_until_acknowledged() {
    let (mut app, entity, extractor) = bridged_client(0);

    synthesize_server_snapshot::<BridgeState>(&mut app.world, entity, &extractor);
    app.update();

    let buffer = app.world.resource::<InputBuffer<BridgeInput>>();
    assert_eq!(buffer.first_seq(), Some(InputSeq::FIRST));
    assert_eq!(
        app.world.resource::<PredictedState<BridgeState>>().current,
        BridgeState { x: 5 }
    );
}

#[test]
fn disconnect_clears_acks_arriving_in_the_same_frame_in_either_plugin_order() {
    use crate::core::error::DisconnectReason;
    use crate::core::net::NetEvent;
    use crate::prediction::plugin::PredictionPlugin;

    for prediction_first in [true, false] {
        let mut app = App::new();
        let entity = app.world.spawn();
        let server = ConnectionId(1);
        let prediction = PredictionPlugin::new(BridgeState { x: 0 }, || BridgeInput { dx: 0 }).with_server(server);
        let bridge = PredictionReplicationBridge::new(entity, |_, _| None::<BridgeState>);
        if prediction_first {
            app.add_plugin(prediction);
            app.add_plugin(bridge);
        } else {
            app.add_plugin(bridge);
            app.add_plugin(prediction);
        }
        let inbox = NetInbox::<PredictionInputAck>::new();
        inbox.handle().lock().unwrap().push_back(NetIncoming {
            from: server,
            channel: ChannelKind::Unreliable,
            message: PredictionInputAck {
                last_processed_input: InputSeq(501),
            },
        });
        app.add_resource(inbox);
        app.world.resource_mut::<LatestProcessedInput>().seq = Some(InputSeq(500));
        app.world.register_event::<NetEvent>();
        app.world.send_event(NetEvent::Disconnected {
            conn: server,
            reason: DisconnectReason::RemoteClose,
        });

        app.update();

        assert_eq!(app.world.resource::<LatestProcessedInput>().seq, None);
        assert_eq!(app.world.resource::<PredictionConfig>().server_conn, None);
    }
}
