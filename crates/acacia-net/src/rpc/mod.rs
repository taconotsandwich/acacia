//! Typed RPCs over `NetMessage`.
//!
//! Implements the `rpc/` module described in the design notes §RPCs
//! (~lines 658-675). RPCs are plain `NetMessage` events with a direction
//! marker and (for client-bound delivery) a target routing helper.
//!
//! # Surface
//!
//! - [`ServerRpcMarker`] / [`ClientRpcMarker`]: zero-method tag traits
//!   emitted by the `#[derive(ServerRpc)]` / `#[derive(ClientRpc)]` proc
//!   macros. They exist purely so the plugin's registration helpers can
//!   refuse non-RPC types at compile time -- the wire format is the
//!   plain `NetMessage` layout (path-hashed `MessageTypeId`).
//! - [`RpcTarget`]: routing enum for `ClientRpc` (server-to-client
//!   direction). `Single` / `All` route by `ConnectionId`; `Owner` /
//!   `Others` resolve through the `NetworkOwner` component on a
//!   game-supplied entity.
//! - [`RpcSender`]: thin wrapper around a typed `Sender<T>` that knows
//!   how to dispatch to an `RpcTarget`. `send_rpc(world, entity, target,
//!   msg)`. The `world` reference is used for `NetworkOwner` lookups in
//!   the `Owner` / `Others` cases; pass `None` for the entity if you
//!   only ever use `All` / `Single`.
//! - [`RpcPlugin`]: composes onto a `NetPlugin` to declare the inbound
//!   and outbound channels for a `ServerRpc` / `ClientRpc` type. Each
//!   call to `register_server_rpc::<T>()` / `register_client_rpc::<T>()`
//!   opens the appropriate direction at construction time.
//!
//! # Channel
//!
//! All RPCs default to `ChannelKind::ReliableOrdered`. The spec calls for
//! per-RPC selection (reliable for state-changing, unreliable for
//! ephemeral VFX); a future `#[server_rpc(channel = "...")]` attribute
//! parameter is a W5+ follow-up (see the derive crate's TODO).
//!
//! # Authority
//!
//! When the `authority` feature is enabled alongside `rpc`, the
//! [`enforce_owner`] helper resolves `NetworkOwner` for an entity and
//! drops the RPC (with `tracing::warn!`) if the sender claims to act on
//! behalf of an entity they don't own. The helper is exposed as a free
//! function so user systems can apply it inside their inbox drain loop;
//! interception inside `NetInbox<T>` itself is intentionally not done so
//! that the RPC layer remains a layer over `NetMessage` rather than a
//! parallel inbox surface.

#[cfg(feature = "native-script-replication")]
#[doc(hidden)]
pub mod generated;
#[cfg(feature = "native-script-replication")]
pub mod net_serializable;
mod plugin;
mod sender;
#[cfg(feature = "native-script-replication")]
pub mod wire;

#[cfg(feature = "script-replication")]
pub(crate) mod admission;
#[cfg(feature = "script-replication")]
pub(crate) mod budget;
#[cfg(feature = "script-replication")]
pub(crate) mod dispatch;
#[cfg(feature = "script-replication")]
pub(crate) mod entity;
#[cfg(feature = "script-replication")]
mod entity_dispatch;
#[cfg(feature = "script-replication")]
pub(crate) mod entity_send;
#[cfg(feature = "script-replication")]
pub(crate) mod registration;
#[cfg(feature = "script-replication")]
#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
pub(crate) mod script_commands;
#[cfg(feature = "script-replication")]
pub use entity::{
    MAX_SCRIPT_RPC_PAYLOAD_BYTES, ScriptRpcCall, ScriptRpcContext, ScriptRpcDirection,
    ScriptRpcError, ScriptRpcInbox, ScriptRpcInvocation, ScriptRpcMethod, ScriptRpcPhase,
    ScriptRpcWireError,
};
#[cfg(feature = "script-replication")]
pub use entity_dispatch::take_script_rpc;
#[cfg(feature = "script-replication")]
pub use entity_send::queue_script_rpc;

pub use plugin::{RpcPlugin, RpcRole, register_client_rpc, register_server_rpc};
pub use sender::{
    ClientRpcSender, RpcDispatchError, RpcTarget, broadcast_rpc, client_rpc_sender_for, send_rpc,
};

#[cfg(feature = "authority")]
mod authority;
#[cfg(feature = "authority")]
pub use authority::{ServerRpcDropReason, enforce_owner, validate_server_rpc};

/// Zero-method marker emitted by `#[derive(ServerRpc)]`. Sealed-ish via
/// the procedural macro: users only acquire an `impl` through the derive.
///
/// `ServerRpc`-marked types travel **client -> server** and are received
/// on the server through `Res<NetInbox<T>>`.
pub trait ServerRpcMarker: crate::core::message::NetMessage {}

/// Zero-method marker emitted by `#[derive(ClientRpc)]`.
///
/// `ClientRpc`-marked types travel **server -> client** and are received
/// on the client through `Res<NetInbox<T>>`. The sender selects which
/// connection(s) receive the payload via [`RpcTarget`].
pub trait ClientRpcMarker: crate::core::message::NetMessage {}

#[cfg(feature = "script-replication")]
mod input;
#[cfg(feature = "script-replication")]
pub use input::ScriptRpcExecution;

#[cfg(feature = "script-replication")]
pub(crate) mod prediction;
