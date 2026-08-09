//! Server snapshot envelope.
//!
//! The server sends a `ServerSnapshot<S>` carrying authoritative state for
//! the predicted entity together with `last_processed_input`. The client
//! receives them via the standard `Res<NetInbox<ServerSnapshot<S>>>`
//! mechanism (W3 core).
//!
//! `S` is the user's predicted-state type. It must `: Predicted` so
//! reconciliation can compare snapshots and re-apply buffered inputs.
//!
//! `ServerSnapshot<S>` is a generic `NetMessage`. Each concrete `S` produces
//! a distinct wire type, so different snapshot shapes do not collide.

use serde::{Deserialize, Serialize};

use crate::core::message::{MessageTypeId, NetMessage};
use crate::prediction::seq::InputSeq;

/// Snapshot of one predicted entity's authoritative state at a server tick.
///
/// The server fills `last_processed_input` with the highest input seq it
/// has consumed from this client so far; the client uses it to discard
/// confirmed inputs and to decide whether reconciliation is needed.
///
/// W6 INTEGRATION NOTE (ServerSnapshot<S> vs ReplicationMessage): W6
/// shipped a client-side bridge (Option (b) in the W4.5 integration
/// prompt) at `prediction::bridge::PredictionReplicationBridge<S>`. The
/// bridge synthesizes a `ServerSnapshot<S>` from the latest applied
/// `ReplicationMessage` for the predicted entity, paired with a tiny
/// server-emitted `PredictionInputAck` carrying `last_processed_input`.
/// The bridge is opt-in; games can still ship a standalone
/// `ServerSnapshot<S>` stream via the existing `PredictionPlugin::
/// register_net` path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerSnapshot<S> {
    pub last_processed_input: InputSeq,
    pub state: S,
}

impl<S> ServerSnapshot<S> {
    pub fn new(last_processed_input: InputSeq, state: S) -> Self {
        Self {
            last_processed_input,
            state,
        }
    }
}

// Auto-implement `NetMessage` for `ServerSnapshot<S>` for any `S` that is
// serialisable. We can't use `#[derive(NetMessage)]` here because the derive
// runs at the user's site; the generic impl below is the equivalent.
//
// `MessageTypeId` is derived from the canonical path
// `"acacia_net::prediction::snapshot::ServerSnapshot<{S::type_name()}>"`.
// `S` is required to implement `NetMessage` so a stable type name exists.
//
// This means: a `ServerSnapshot<PlayerState>` declared on the client and
// server produces the same `MessageTypeId` iff `PlayerState` produces the
// same id on both sides. That is the standard `NetMessage` contract.
impl<S> NetMessage for ServerSnapshot<S>
where
    S: NetMessage + Clone + Send + Sync + 'static,
    S: Serialize + for<'de> Deserialize<'de>,
{
    fn type_id() -> MessageTypeId {
        // We compose: outer path + leaf-name "ServerSnapshot" + inner type name.
        // The inner-type-name suffix differentiates `ServerSnapshot<A>` from
        // `ServerSnapshot<B>` on the wire.
        let module = "acacia_net::prediction::snapshot";
        let leaf = "ServerSnapshot";
        let inner = S::type_name();
        // Use the existing `from_path` constructor by including the inner
        // type name in the leaf segment.
        let composed_leaf = format!("{leaf}<{inner}>");
        MessageTypeId::from_path(module, &composed_leaf)
    }

    fn type_name() -> &'static str {
        // Best-effort static -- the runtime-composed name above is the
        // wire-stable identifier. This `&'static str` exists for logging.
        "ServerSnapshot"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Define a minimal NetMessage manually for tests (we can't pull in the
    // derive crate inside this file's #[cfg(test)] without test plumbing).
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct MockState {
        x: i32,
    }

    impl NetMessage for MockState {
        fn type_id() -> MessageTypeId {
            MessageTypeId::from_path("test", "MockState")
        }
        fn type_name() -> &'static str {
            "MockState"
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct OtherState {
        y: i32,
    }

    impl NetMessage for OtherState {
        fn type_id() -> MessageTypeId {
            MessageTypeId::from_path("test", "OtherState")
        }
        fn type_name() -> &'static str {
            "OtherState"
        }
    }

    #[test]
    fn different_inner_state_types_produce_different_ids() {
        let a = <ServerSnapshot<MockState> as NetMessage>::type_id();
        let b = <ServerSnapshot<OtherState> as NetMessage>::type_id();
        assert_ne!(a, b);
    }

    #[test]
    fn same_inner_state_type_produces_stable_id() {
        let a = <ServerSnapshot<MockState> as NetMessage>::type_id();
        let b = <ServerSnapshot<MockState> as NetMessage>::type_id();
        assert_eq!(a, b);
    }

    #[test]
    fn snapshot_round_trip_via_postcard() {
        let snap = ServerSnapshot::new(InputSeq(42), MockState { x: 7 });
        let bytes = crate::core::codec::encode_bounded_str(&snap).unwrap();
        let back: ServerSnapshot<MockState> =
            crate::core::codec::decode_bounded_str(&bytes).unwrap();
        assert_eq!(snap, back);
    }
}
