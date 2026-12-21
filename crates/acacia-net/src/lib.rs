//! `acacia-net` -- the engine's networking core.
//!
//! This crate provides:
//! - `core/` (always on): connections, channels, typed messages, framing, and
//!   engine integration via `NetPlugin`.
//! - Game-layer modules behind Cargo features (`replication`, `prediction`,
//!   `interpolation`, `interest`, `authority`, `rpc`). All six ship now;
//!   W6 wired cross-module integration on top of the per-module
//!   foundations.
//!
//! # W6 cross-module integration
//!
//! Six modules compose together via [`AllPlugins`]. The integration story:
//!
//! 1. **Schedule ordering**: every module installs its exclusive systems in
//!    named sets (`net_validate`, `net_interest`, `net_sync`, etc.) and
//!    declares the required `configure_set_order` edges. [`AllPlugins`] still
//!    provides the canonical module group, but correctness no longer depends
//!    on plugin-add order inside a phase.
//!
//! 2. **`NetInbox<ReplicationMessage>` dual-consumer** (Tier-1.1):
//!    `replication::systems::net_apply_client` is the canonical drainer.
//!    It populates [`ReplicationApplied`](crate::ReplicationApplied), a
//!    per-frame fan-out buffer. `interpolation::systems::net_interp_ingest`
//!    reads from `ReplicationApplied` if present, falling back to draining
//!    the inbox directly when no replication client is installed. See
//!    `replication/applied.rs` for the design rationale.
//!
//! 3. **Prediction <-> Replication bridge** (Tier-1.2):
//!    `prediction::bridge::PredictionReplicationBridge<S>` consumes
//!    `ReplicationApplied` for the predicted entity, pairs it with a
//!    server-emitted [`PredictionInputAck`](crate::PredictionInputAck)
//!    carrying `last_processed_input`, and synthesizes
//!    `ServerSnapshot<S>` into the prediction reconciliation inbox.
//!    Gated on `cfg(all(feature = "prediction", feature = "replication"))`.
//!
//! 4. **Disconnect cascade**: each module installs an `EarlyUpdate`
//!    `NetEvent::Disconnected` handler:
//!     - Replication drops `ReplicationAcks::by_conn[conn]`.
//!     - Interest drops `InterestTracker::client_sets[conn]` and view origins.
//!     - Authority drops `ValidationBaseline` entries for entities owned by
//!       the departed connection.
//!     - Interpolation resets `RenderClock` on any disconnect.
//!
//! # Plugin group order
//!
//! Canonical order:
//!
//! ```text
//! 1. NetPlugin                    // installs net_drain + net_flush
//! 2. AuthorityPlugin    (optional) // installs net_validate
//! 3. InterestPlugin     (optional) // installs net_interest
//! 4. ReplicationPlugin  (optional) // installs net_sync / net_apply_client
//! 5. InterpolationPlugin (optional) // installs net_interp_ingest/apply
//! 6. RpcPlugin           (optional)
//! 7. PredictionPlugin<S> (optional, generic — added separately)
//! 8. PredictionReplicationBridge<S> (optional, generic — after PredictionPlugin)
//! ```
//!
//! In each `LateUpdate`, set ordering makes exclusive systems run in this order:
//! `net_validate -> net_interest -> net_sync -> net_flush`, which is the
//! required ordering. In each `Update`:
//! `net_apply_client -> net_interp_ingest -> net_interp_apply`.

#![allow(clippy::result_large_err)]

extern crate self as acacia_net;

#[doc(hidden)]
pub mod __private;
#[forbid(unsafe_code)]
pub mod core;
#[forbid(unsafe_code)]
pub mod engine;
#[forbid(unsafe_code)]
pub mod inspection;
#[forbid(unsafe_code)]
pub mod plugins;

// C ABI for the C# bridge. Off by default; the module rustdoc is the contract
// C# agents consume.
#[cfg(feature = "script-bridge")]
pub mod ffi;

/// Keep the networking C exports reachable from `acacia-net-cdylib`.
pub fn retain_cdylib_exports() {
    #[cfg(feature = "script-bridge")]
    ffi::retain_managed_exports();
}

pub mod script;

#[cfg(test)]
#[path = "tests/test_dispatch/mod.rs"]
mod test_dispatch;

// Game-layer modules.
#[cfg(feature = "authority")]
#[forbid(unsafe_code)]
pub mod authority;
#[cfg(feature = "interest")]
#[forbid(unsafe_code)]
pub mod interest;
#[cfg(feature = "interpolation")]
#[forbid(unsafe_code)]
pub mod interpolation;
#[cfg(feature = "prediction")]
#[forbid(unsafe_code)]
pub mod prediction;
#[cfg(feature = "replication")]
#[forbid(unsafe_code)]
pub mod replication;
#[cfg(feature = "rpc")]
#[forbid(unsafe_code)]
pub mod rpc;

// -- Re-exports for the common surface --------------------------------------

pub use crate::core::auth::{
    AuthHandler, AuthResult, ClientData, NetworkCredentials, NetworkCredentialsError, RejectReason,
};
pub use crate::core::channel::ChannelKind;
pub use crate::core::error::{DisconnectReason, NetError};
pub use crate::core::join_ticket::{
    IssuedJoinTicket, JoinTicketAuthenticator, JoinTicketConfigError, JoinTicketIdentity, JoinTicketIssueError,
    JoinTicketIssuer, JoinTicketSigningKey, JoinTicketValidationError, JoinTicketValidationOptions,
    MAX_JOIN_TICKET_AUDIENCE_BYTES, MAX_JOIN_TICKET_BYTES, MAX_JOIN_TICKET_CLAIMS_BYTES,
    MAX_JOIN_TICKET_REPLAY_CAPACITY,
};
pub use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
pub use crate::core::message::{MessageTypeId, NetInbox, NetIncoming, NetMessage};
pub use crate::core::net::{
    ConnectionId, NetEvent, NetSession, NetStats, SessionGeneration, SessionRole, SessionState, SessionStatus,
};
pub use crate::core::plugin::NetPlugin;
pub use crate::core::sender::Sender;
pub use crate::core::transport::TransportConfig;
#[cfg(any(feature = "quic", feature = "websocket"))]
pub use crate::core::transport::listeners::{NetworkListener, ServerListeners};
#[cfg(feature = "quic")]
pub use crate::core::transport::quic::{
    NetworkServerIdentity, QuicClientTrust, QuicConfigError, QuicEndpointConfig, QuicLocalDevelopmentIdentity,
};
#[cfg(feature = "websocket")]
pub use crate::core::transport::websocket::WebSocketServerSecurity;
pub use crate::plugins::AllPlugins;

#[cfg(feature = "authority")]
pub use crate::authority::{
    AuthorityPlugin, Health, NET_VALIDATE_SET, NetworkAuthorityScope, NetworkOwner, NetworkValidator,
    ValidationBaseline, ValidationCtx, ValidationOutcome, ValidationStats, ValidatorRegistry, Velocity, ViolationKind,
};

#[cfg(feature = "tap")]
pub use crate::core::tap::{RawInbound, RawTap};

// Re-export the derive so users can write `#[derive(NetMessage)]`.
// The derive and the trait share a name; this is intentional and mirrors how
// `serde::Serialize` works.
pub use acacia_net_derive::NetMessage;

// Same trick for `#[derive(Replicated)]` -- only exported when the
// `replication` feature is on (so disabling the feature really removes the
// surface).
#[cfg(feature = "replication")]
pub use acacia_net_derive::Replicated;

// RPC derives + surface, gated on the `rpc` feature.
#[cfg(feature = "native-script-replication")]
pub use acacia_net_derive::network_methods;
#[cfg(feature = "rpc")]
pub use acacia_net_derive::{ClientRpc, ServerRpc};

#[cfg(feature = "rpc")]
pub use crate::rpc::{
    ClientRpcMarker, ClientRpcSender, RpcDispatchError, RpcPlugin, RpcRole, RpcTarget, ServerRpcMarker, broadcast_rpc,
    client_rpc_sender_for, register_client_rpc, register_server_rpc, send_rpc,
};

#[cfg(all(feature = "rpc", feature = "authority"))]
pub use crate::rpc::{ServerRpcDropReason, enforce_owner, validate_server_rpc};

#[cfg(feature = "interpolation")]
pub use crate::interpolation::{
    Interpolate, Interpolated, InterpolationConfig, InterpolationPlugin, InterpolationRegistry, NET_INTERP_SET,
    RenderClock, SnapshotBuffer, SnapshotEntry,
};

// W6: replication-side fan-out resource (resolves the NetInbox dual-consumer
// collision between replication's apply system and interpolation's ingest
// system; see `replication/applied.rs`).
#[cfg(feature = "replication")]
pub use crate::replication::{AppliedMessage, ReplicationApplied};

#[cfg(feature = "script-replication")]
pub use crate::replication::{EcsIrReplicationPlugin, EcsIrReplicationStatus};

#[cfg(feature = "prediction")]
pub use crate::prediction::{
    InputBuffer, InputEnvelope, InputFrame, InputProducer, InputSeq, Predicted, PredictedState, PredictionConfig,
    PredictionPlugin, PredictionStats, ServerInputHandler, ServerPredictionPlugin, ServerSnapshot,
};

// W6: prediction <-> replication bridge.
#[cfg(all(feature = "prediction", feature = "replication"))]
pub use crate::prediction::{
    LatestProcessedInput, PredictionInputAck, PredictionReplicationBridge, ServerPredictionAckPlugin,
    emit_prediction_input_ack,
};

#[cfg(all(test, feature = "script-replication"))]
#[path = "tests/node_assets.rs"]
mod test_node_assets;
