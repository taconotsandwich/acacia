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
//! See the design notes for the locked spec.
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
//! ordering the spec requires. In each `Update`:
//! `net_apply_client -> net_interp_ingest -> net_interp_apply`.

#![allow(clippy::result_large_err)]

#[forbid(unsafe_code)]
pub mod core;

// C ABI for the C# bridge. Off by default; see
// `crates/acacia-net/FFI_CONTRACT.md` for the contract C# agents consume.
#[cfg(feature = "ffi")]
pub mod ffi;
#[cfg(test)]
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
    JoinTicketAuthenticator, JoinTicketConfigError, JoinTicketIdentity, JoinTicketSigningKey,
    JoinTicketValidationError, JoinTicketValidationOptions, MAX_JOIN_TICKET_AUDIENCE_BYTES,
    MAX_JOIN_TICKET_BYTES, MAX_JOIN_TICKET_CLAIMS_BYTES, MAX_JOIN_TICKET_REPLAY_CAPACITY,
};
pub use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
pub use crate::core::message::{MessageTypeId, NetInbox, NetIncoming, NetMessage};
pub use crate::core::net::{
    ConnectionId, NetEvent, NetStats, NetworkSession, SessionGeneration, SessionRole, SessionState,
    SessionStatus,
};
pub use crate::core::plugin::NetPlugin;
pub use crate::core::sender::Sender;
#[cfg(feature = "quic")]
pub use crate::core::transport::quic::{
    QuicClientTrust, QuicConfigError, QuicEndpointConfig, QuicLocalDevelopmentIdentity,
    QuicServerIdentity,
};
pub use crate::core::transport::TransportConfig;

#[cfg(feature = "authority")]
pub use crate::authority::{
    AuthorityPlugin, Health, NetworkAuthorityScope, NetworkOwner, NetworkValidator,
    ValidationBaseline, ValidationCtx, ValidationOutcome, ValidationStats, ValidatorRegistry,
    Velocity, ViolationKind, NET_VALIDATE_SET,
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
#[cfg(feature = "rpc")]
pub use acacia_net_derive::{ClientRpc, ServerRpc};

#[cfg(feature = "rpc")]
pub use crate::rpc::{
    broadcast_rpc, client_rpc_sender_for, register_client_rpc, register_server_rpc, send_rpc,
    ClientRpcMarker, ClientRpcSender, RpcDispatchError, RpcPlugin, RpcRole, RpcTarget,
    ServerRpcMarker,
};

#[cfg(all(feature = "rpc", feature = "authority"))]
pub use crate::rpc::{enforce_owner, validate_server_rpc, ServerRpcDropReason};

#[cfg(feature = "interpolation")]
pub use crate::interpolation::{
    Interpolate, Interpolated, InterpolationConfig, InterpolationPlugin, InterpolationRegistry,
    RenderClock, SnapshotBuffer, SnapshotEntry, NET_INTERP_SET,
};

// W6: replication-side fan-out resource (resolves the NetInbox dual-consumer
// collision between replication's apply system and interpolation's ingest
// system; see `replication/applied.rs`).
#[cfg(feature = "replication")]
pub use crate::replication::{AppliedMessage, ReplicationApplied};

#[cfg(feature = "managed-replication")]
pub use crate::replication::{EcsIrReplicationPlugin, EcsIrReplicationStatus};

#[cfg(feature = "prediction")]
pub use crate::prediction::{
    InputBuffer, InputEnvelope, InputFrame, InputProducer, InputSeq, Predicted, PredictedState,
    PredictionConfig, PredictionPlugin, PredictionStats, ServerInputHandler,
    ServerPredictionPlugin, ServerSnapshot,
};

// W6: prediction <-> replication bridge.
#[cfg(all(feature = "prediction", feature = "replication"))]
pub use crate::prediction::{
    emit_prediction_input_ack, LatestProcessedInput, PredictionInputAck,
    PredictionReplicationBridge, ServerPredictionAckPlugin,
};

// ---------------------------------------------------------------------------
// Plugin composition helper
// ---------------------------------------------------------------------------

/// Canonical networking plugin group. Adds the feature-gated modules to an
/// `App` and lets their named system-set ordering edges define the runtime
/// order.
///
/// W6 INTEGRATION NOTE: this group is the canonical entry point for users
/// who want all modules wired correctly. The add order below mirrors the
/// conceptual data flow, but correctness comes from each module's
/// `configure_set_order` calls rather than relying on insertion order. The
/// conceptual order is:
///
/// ```text
///   1. NetPlugin                  // net_drain (EarlyUpdate), net_flush (LateUpdate)
///   2. AuthorityPlugin   (opt)    // net_validate (LateUpdate) -- before net_sync
///   3. InterestPlugin    (opt)    // net_interest (LateUpdate) -- before net_sync
///   4. ReplicationPlugin (opt)    // net_sync (LateUpdate) on server; net_apply
///                                 // (Update) on client; ReplicationApplied fan-out
///   5. InterpolationPlugin (opt)  // net_interp (Update) -- after net_apply, reads
///                                 // ReplicationApplied
///   6. RpcPlugin           (opt)  // rpc dispatch (Update) -- after net_drain
/// ```
///
/// Within `LateUpdate`, set ordering yields: `net_validate -> net_interest ->
/// net_sync -> net_flush` (server) or `net_send_acks -> net_flush`
/// (client). Within `Update`: `net_apply_client -> net_interp_ingest ->
/// net_interp_apply -> rpc_dispatch`.
///
/// Prediction (and its `PredictionReplicationBridge<S>`) is not included
/// because its generic parameters do not fit a uniform group; add
/// `PredictionPlugin::<S>::new(...)` and any bridge plugin directly after
/// this group.
///
/// Usage:
///
/// ```ignore
/// let net = NetPlugin::new().transport(...).same_thread();
/// let rep = ReplicationPlugin::server(&net);
/// rep.replicate::<Health>();
/// app.add_plugins(acacia_net::AllPlugins {
///     net,
///     authority: Some(AuthorityPlugin::new()),
///     interest: Some(InterestPlugin::new(tracker)),
///     replication: Some(rep),
///     interpolation: None,  // server-side example
///     rpc: Some(RpcPlugin::new()),
/// });
/// ```
///
/// Exclusive systems honor the named set ordering declared by each module, so
/// this group is a convenience wrapper for the canonical full stack.
pub struct AllPlugins {
    pub net: NetPlugin,
    #[cfg(feature = "authority")]
    pub authority: Option<crate::authority::AuthorityPlugin>,
    #[cfg(feature = "interest")]
    pub interest: Option<crate::interest::InterestPlugin>,
    #[cfg(feature = "replication")]
    pub replication: Option<crate::replication::ReplicationPlugin>,
    #[cfg(feature = "interpolation")]
    pub interpolation: Option<crate::interpolation::InterpolationPlugin>,
    #[cfg(feature = "rpc")]
    pub rpc: Option<crate::rpc::RpcPlugin>,
}

impl acacia_app::PluginGroup for AllPlugins {
    fn build(self, app: &mut acacia_app::App) {
        // 1. Core first: net_drain (EarlyUpdate) + net_flush (LateUpdate)
        //    marker sets and the NetworkSession resource.
        app.add_plugin(self.net);

        // 2-4. Authority -> Interest -> Replication. Each plugin also
        // declares named set-ordering edges for the LateUpdate pipeline:
        // validate -> interest filter -> sync.
        #[cfg(feature = "authority")]
        if let Some(p) = self.authority {
            app.add_plugin(p);
        }
        #[cfg(feature = "interest")]
        if let Some(p) = self.interest {
            app.add_plugin(p);
        }
        #[cfg(feature = "replication")]
        if let Some(p) = self.replication {
            app.add_plugin(p);
        }
        // 5. Interpolation after Replication: the client-side apply
        // path runs in Update and the interpolation ingest also runs
        // in Update. Inserting interpolation after replication keeps
        // the canonical Update-phase order (replication apply ->
        // ReplicationApplied fan-out -> interpolation ingest -> apply).
        #[cfg(feature = "interpolation")]
        if let Some(p) = self.interpolation {
            app.add_plugin(p);
        }
        // 6. RPC last in the Update-phase chain: RPC dispatch runs in
        // Update and uses `NetworkSession::send` / `NetInbox<T>` for typed RPC
        // messages. Putting it after interpolation means that any
        // RPC that calls into "the smoothed transform" sees the
        // post-interpolation value.
        #[cfg(feature = "rpc")]
        if let Some(p) = self.rpc {
            app.add_plugin(p);
        }
    }
}
