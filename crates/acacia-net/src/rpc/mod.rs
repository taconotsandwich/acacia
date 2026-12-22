//! Calls to the methods of a script instance on another peer.
//!
//! A server RPC goes from a client to the server, a client RPC from the server to the peers that an
//! [`RpcTarget`] names. Both name the entity they are sent on, and run on that entity's script on
//! the receiving side.
//!
//! - `queue_script_rpc` queues a call once `admission` accepts its direction and finds its
//!   recipients. The queue is flushed after the snapshots of the same frame, over the
//!   `ReliableOrdered` channel that carries them.
//! - `ScriptRpcInbox` holds the registered methods and the calls that arrived. It refuses a replay,
//!   a call in the wrong direction and, for a method that requires it, a sender that does not own
//!   the entity.
//! - `take_script_rpc` hands out the next call whose session, entity and owner still hold when it
//!   runs.
//! - `generated` is what the expansion of `#[network_methods]` calls to send and to read arguments.

#[cfg(feature = "native-script-replication")]
pub mod generated;
mod target;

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
    MAX_SCRIPT_RPC_PAYLOAD_BYTES, RpcContext, RpcPhase, ScriptRpcCall, ScriptRpcDirection, ScriptRpcError,
    ScriptRpcInbox, ScriptRpcInvocation, ScriptRpcMethod, ScriptRpcWireError,
};
#[cfg(feature = "script-replication")]
pub use entity_dispatch::take_script_rpc;
#[cfg(feature = "script-replication")]
pub use entity_send::queue_script_rpc;

pub use target::RpcTarget;

/// Marks a message that `#[derive(ServerRpc)]` declares as sent from a client to the server.
pub trait ServerRpcMarker: crate::core::message::NetMessage {}

/// Marks a message that `#[derive(ClientRpc)]` declares as sent from the server to clients.
pub trait ClientRpcMarker: crate::core::message::NetMessage {}

#[cfg(feature = "script-replication")]
mod input;
#[cfg(feature = "script-replication")]
pub use input::ScriptRpcExecution;

#[cfg(feature = "script-replication")]
pub(crate) mod prediction;
