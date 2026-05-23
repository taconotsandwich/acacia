//! `acacia-net` -- the engine's networking core.
//!
//! This crate provides:
//! - `core/` (always on): connections, channels, typed messages, framing, and
//!   engine integration via `NetPlugin`.
//! - Game-layer modules behind Cargo features (`replication`, `prediction`,
//!   `interpolation`, `interest`, `authority`, `rpc`). For W3 these are
//!   declared as features but the implementations are empty -- they land in
//!   W4-W5.
//!
//! See the design notes for the locked spec.
//!
//! # Plugin add order
//!
//! TODO(acacia-ecs): exclusive systems do not currently honor named-set
//! ordering edges (see `acacia-ecs/src/schedule/executor.rs:178-193`,
//! `:285-287`, `:300-313`). All real W4 module work runs in exclusive
//! systems, so `configure_set_order` is a no-op for them today. Until
//! that ECS limitation is fixed, the **plugin add order is load-bearing**.
//!
//! Canonical order:
//!
//! ```text
//! 1. NetPlugin                    // installs net_drain + net_flush
//! 2. AuthorityPlugin (optional)   // installs net_validate
//! 3. InterestPlugin  (optional)   // installs net_interest
//! 4. ReplicationPlugin (optional) // installs net_sync
//! 5. PredictionPlugin (optional)
//! ```
//!
//! In each `LateUpdate`, exclusive systems then run in this order:
//! `net_validate -> net_interest -> net_sync -> net_flush`, which is the
//! ordering the spec requires. The named-set markers register the same
//! ordering for the day exclusive systems start honoring it.

#![allow(clippy::result_large_err)]

pub mod core;

// W4-W5 game-layer modules. The Cargo features exist; the directories ship as
// placeholder `mod.rs` files so the spec layout is realised on disk.
#[cfg(feature = "authority")]
pub mod authority;
#[cfg(feature = "interest")]
pub mod interest;
#[cfg(feature = "interpolation")]
pub mod interpolation;
#[cfg(feature = "prediction")]
pub mod prediction;
#[cfg(feature = "replication")]
pub mod replication;
#[cfg(feature = "rpc")]
pub mod rpc;

// -- Re-exports for the common surface --------------------------------------

pub use crate::core::auth::{AuthHandler, AuthResult, ClientData, RejectReason};
pub use crate::core::channel::ChannelKind;
pub use crate::core::error::{DisconnectReason, NetError};
pub use crate::core::message::{MessageTypeId, NetInbox, NetIncoming, NetMessage};
pub use crate::core::net::{ConnectionId, Net, NetEvent};
pub use crate::core::plugin::NetPlugin;
pub use crate::core::sender::Sender;

#[cfg(feature = "authority")]
pub use crate::authority::{
    AuthorityPlugin, Health, NetworkAuthorityScope, NetworkOwner, NetworkValidator,
    ValidationBaseline, ValidationCtx, ValidationOutcome, ValidatorRegistry, Velocity,
    ViolationKind, NET_VALIDATE_SET,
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

// ---------------------------------------------------------------------------
// Plugin composition helper
// ---------------------------------------------------------------------------

/// Canonical-order plugin group. Adds the four W4 plugins to an `App` in
/// the order documented at the crate root, side-stepping the
/// exclusive-systems-bypass-set-ordering limitation in `acacia-ecs`.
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
/// });
/// ```
///
/// Prediction is not included because its generic parameters do not fit a
/// uniform group; add `PredictionPlugin::<S>::new(...)` and
/// `ServerPredictionPlugin::<I>::new()` directly after this group.
///
/// TODO(acacia-ecs): once exclusive systems honor named-set ordering, this
/// group becomes a convenience rather than a correctness requirement.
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
}

impl acacia_app::PluginGroup for AllPlugins {
    fn build(self, app: &mut acacia_app::App) {
        // Core first: net_drain (EarlyUpdate) + net_flush (LateUpdate)
        // marker sets and the Net resource.
        app.add_plugin(self.net);

        // Authority before Interest before Replication. This is the
        // ordering the spec requires: validate -> interest filter -> sync.
        // Plugin-add order determines exclusive-system insertion order,
        // which is what `acacia-ecs` honors today (see TODO at crate root).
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
        // Interpolation after Replication: the client-side apply path
        // runs in Update and the interpolation pass also runs in
        // Update, so adding interpolation after replication keeps the
        // exclusive-system insertion order (replication apply ->
        // interpolation ingest/apply) consistent with the canonical
        // semantic ("replication writes snap-applied components first,
        // interpolation then smooths the opt-in subset").
        #[cfg(feature = "interpolation")]
        if let Some(p) = self.interpolation {
            app.add_plugin(p);
        }
    }
}
