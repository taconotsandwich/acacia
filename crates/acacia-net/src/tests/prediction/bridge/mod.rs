use super::*;

use crate::prediction::buffer::{InputBuffer, InputFrame};
use crate::prediction::systems::{net_reconcile_system, PredictedState, PredictionConfig};
use crate::replication::applied::AppliedMessage;
use crate::replication::wire::ReplicationMessage;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct BridgeInput {
    dx: i32,
}

impl NetMessage for BridgeInput {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test::prediction::bridge", "BridgeInput")
    }
    fn type_name() -> &'static str {
        "BridgeInput"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct BridgeState {
    x: i32,
}

impl NetMessage for BridgeState {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_path("test::prediction::bridge", "BridgeState")
    }
    fn type_name() -> &'static str {
        "BridgeState"
    }
}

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
