//! `acacia-net` -- the engine's networking core.
//!
//! This crate provides:
//! - `core/` (always on): connections, channels, typed messages, framing, and
//!   engine integration via `NetPlugin`.
//! - The game layer behind the `replication` feature: `replication`, `rpc`,
//!   `prediction`, `interpolation`, `interest` and `authority`.
//!
//! # How the modules compose
//!
//! `EcsIrReplicationPlugin` replicates the state of scripts over the session
//! that `NetPlugin` runs. `AuthorityPlugin` and `InterestPlugin` are optional
//! and may be added before or after it:
//!
//! - **Schedule order**: every plugin installs its systems in named sets and
//!   declares its `configure_set_order` edges, so the order inside a phase does
//!   not depend on the order in which plugins are added. An edge to a set that
//!   no plugin installed has no effect. In `EarlyUpdate`:
//!   `net_drain -> net_replication_apply`. In `LateUpdate`: the late updates of
//!   Rust scripts, then `net_validate`, then `net_replication_emit`, then
//!   `net_flush`; `net_interest` also runs before `net_replication_emit`.
//! - **Disconnect cascade**: each module cleans up in `EarlyUpdate`, after
//!   `net_drain`. On `NetEvent::Disconnected`, interest drops the client's
//!   relevancy set and view origin, and authority drops the validation
//!   baselines of the entities that the connection owned. Script replication
//!   compares its peers with the session's connections, and drops what a peer
//!   that left has confirmed and the entities mapped for it.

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

pub mod script;

#[cfg(all(test, feature = "replication"))]
#[path = "tests/test_dispatch/mod.rs"]
mod test_dispatch;

// Game-layer modules.
#[cfg(feature = "replication")]
#[forbid(unsafe_code)]
pub mod authority;
#[cfg(feature = "replication")]
#[forbid(unsafe_code)]
pub mod interest;
#[cfg(feature = "replication")]
#[forbid(unsafe_code)]
pub mod interpolation;
#[cfg(feature = "replication")]
#[forbid(unsafe_code)]
pub mod prediction;
#[cfg(feature = "replication")]
#[forbid(unsafe_code)]
pub mod replication;
#[cfg(feature = "replication")]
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
pub use crate::core::message::{MessageTypeId, NetInbox, NetMessage};
pub use crate::core::net::{
    ConnectionId, NetEvent, NetSession, NetStats, SessionGeneration, SessionRole, SessionState, SessionStatus,
};
pub use crate::core::plugin::NetPlugin;
pub use crate::core::sender::Sender;
pub use crate::core::transport::TransportConfig;
#[cfg(feature = "quic")]
pub use crate::core::transport::client::NetworkClientOptions;
pub use crate::core::transport::endpoint::{NetworkEndpoint, NetworkTransportKind};
#[cfg(any(feature = "quic", feature = "websocket"))]
pub use crate::core::transport::listeners::{NetworkListener, NetworkServerOptions};
#[cfg(feature = "quic")]
pub use crate::core::transport::quic::{
    NetworkServerIdentity, QuicClientTrust, QuicConfigError, QuicEndpointConfig, QuicLocalDevelopmentIdentity,
};
#[cfg(feature = "websocket")]
pub use crate::core::transport::websocket::WebSocketServerSecurity;

#[cfg(feature = "replication")]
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

// The attributes of a native script's RPCs.
#[cfg(feature = "native-script-replication")]
pub use acacia_net_derive::{client_rpc, network_methods, server_rpc};

#[cfg(feature = "replication")]
pub use crate::rpc::RpcTarget;

#[cfg(feature = "replication")]
pub use crate::replication::{EcsIrReplicationPlugin, EcsIrReplicationStatus};

#[cfg(all(test, feature = "replication"))]
#[path = "tests/node_assets.rs"]
mod test_node_assets;
