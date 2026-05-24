//! Client-side prediction + reconciliation.
//!
//! Spec: the design notes §`prediction/` (~lines 536-565).
//!
//! ## Layout
//!
//! - [`seq`]: monotonic `InputSeq(u32)` with wraparound-safe comparison.
//! - [`buffer`]: `InputBuffer<I>` ring buffer of `InputFrame { seq, input }`.
//! - [`predicted`]: the `Predicted` marker trait users implement on the
//!   state they want client-predicted.
//! - [`snapshot`]: `ServerSnapshot<S>` wire envelope.
//! - [`rollback`]: pinned-neighbor physics rollback (W4 stub, W5 Rapier).
//! - [`systems`]: the two `IntoSystem` functions installed by the plugin.
//! - [`plugin`]: `PredictionPlugin<S>` -- builds the resource + system
//!   wiring on top of W3 core.
//!
//! ## Loop overview
//!
//! Every `FixedUpdate` tick (`net_predict` set):
//!
//! 1. Produce an input via the user closure.
//! 2. Append `InputFrame { seq, input }` to the buffer (monotonic seq).
//! 3. Advance `PredictedState<S>` by one fixed step.
//! 4. Send `InputEnvelope { seq, input }` to the server.
//!
//! Every `Update` tick after `net_drain` (`net_reconcile` set):
//!
//! 1. Drain `NetInbox<ServerSnapshot<S>>`. Keep the snapshot with the
//!    highest `last_processed_input` (wraparound-safe).
//! 2. Discard buffered inputs `<= last_processed_input` (confirmed).
//! 3. Inside `with_pinned_neighbors(entity, radius, ...)`:
//!    a. Snap `PredictedState<S>` to the server's authoritative state.
//!    b. Re-apply every buffered input strictly after
//!       `last_processed_input`, in order.
//!
//! Matching state and mismatching state both take the same path: snap +
//! re-apply. On a match the re-apply produces a bit-identical result
//! (per the `Predicted::apply_input` determinism contract); on a
//! mismatch the visible-state delta is the price of remaining honest
//! about the server's word.
//!
//! ## Mapping to `[Replicated(predict: true)]`
//!
//! The spec (~line 692) defines a `[Replicated(predict: true)]`
//! attribute on the C# side. The intended Rust equivalent is a
//! `#[replicated(predict)]` flag on the replication module's
//! `Replicated` derive (sibling agent's territory). When that lands,
//! `Predicted` is the trait the derive emits an impl for; until then
//! users hand-roll `impl Predicted for MyState`.
//!
//! See [`predicted::Predicted`] for the trait shape.

#[cfg(all(feature = "prediction", feature = "replication"))]
pub mod bridge;
pub mod buffer;
pub mod plugin;
pub mod predicted;
pub mod rollback;
pub mod seq;
pub mod snapshot;
pub mod systems;

#[cfg(all(feature = "prediction", feature = "replication"))]
pub use bridge::{
    emit_prediction_input_ack, net_drain_prediction_input_ack, LatestProcessedInput,
    PredictionInputAck, PredictionReplicationBridge, ServerPredictionAckPlugin, StateExtractor,
};
pub use buffer::{InputBuffer, InputFrame};
pub use plugin::{PredictionPlugin, ServerPredictionPlugin};
pub use predicted::Predicted;
pub use rollback::{with_pinned_neighbors, PredictedEntity, RollbackContext, RollbackStats};
pub use seq::InputSeq;
pub use snapshot::ServerSnapshot;
pub use systems::{
    net_input_recv, net_predict_system, net_reconcile_system, InputEnvelope, InputProducer,
    PredictedState, PredictionConfig, ServerInputHandler,
};
