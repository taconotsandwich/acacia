//! `RpcPlugin` and the per-type registration helpers.
//!
//! The plugin composes onto a `NetPlugin` *before* the latter is added to
//! the `App`. Each call to [`RpcPlugin::register_server_rpc::<T>()`] /
//! [`RpcPlugin::register_client_rpc::<T>()`] declares the inbound/outbound
//! direction for that RPC type on the underlying `NetPlugin`.
//!
//! # Server vs Client orientation
//!
//! - `RpcPlugin::server(plugin)`:
//!   - `register_server_rpc::<T>()` -> open `recv::<T>` (server reads
//!     `Res<NetInbox<T>>`).
//!   - `register_client_rpc::<T>()` -> open `send::<T>` (server emits via
//!     `send_rpc(target, msg)`).
//!
//! - `RpcPlugin::client(plugin)`:
//!   - `register_server_rpc::<T>()` -> open `send::<T>` (client emits via
//!     `Sender<T>::send(server_conn, msg)`).
//!   - `register_client_rpc::<T>()` -> open `recv::<T>` (client reads
//!     `Res<NetInbox<T>>`).
//!
//! All RPCs ride `ChannelKind::ReliableOrdered`. A per-RPC channel knob is
//! a W5+ follow-up (see derive crate TODO).

use acacia_app::{App, Plugin};

use crate::core::channel::ChannelKind;
use crate::core::plugin::{NetPlugin, SenderHandle};
use crate::rpc::{ClientRpcMarker, ServerRpcMarker};

/// Default channel for all RPCs. See module docs.
const RPC_CHANNEL: ChannelKind = ChannelKind::ReliableOrdered;

/// Role this plugin instance plays in the network topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpcRole {
    Server,
    Client,
}

/// Builder. Plug into an `App` after `NetPlugin` has been added.
pub struct RpcPlugin {
    role: RpcRole,
}

impl RpcPlugin {
    /// Construct for the server side. Subsequent `register_*_rpc` calls
    /// open the channels for server semantics (server reads `ServerRpc`s,
    /// sends `ClientRpc`s).
    pub fn server(_plugin: &NetPlugin) -> Self {
        Self {
            role: RpcRole::Server,
        }
    }

    /// Construct for the client side.
    pub fn client(_plugin: &NetPlugin) -> Self {
        Self {
            role: RpcRole::Client,
        }
    }

    pub fn role(&self) -> RpcRole {
        self.role
    }
}

impl Plugin for RpcPlugin {
    fn build(&self, _app: &mut App) {
        // No global resources today. Per-type wiring happened at
        // `register_*_rpc` time against the underlying `NetPlugin`.
        // We keep the `Plugin` impl so `app.add_plugin(rpc)` is valid
        // (lets the W5 follow-up land an RPC registry resource without
        // breaking the caller API).
    }
}

/// Register a `ServerRpc` type `T`.
///
/// Behaviour depends on `role`:
/// - `RpcRole::Server` -> opens recv on the underlying `NetPlugin`.
///   Returns `None` (no sender needed; server reads via `NetInbox<T>`).
/// - `RpcRole::Client` -> opens send. Returns a `SenderHandle<T>` so the
///   caller can resolve it after `App::add_plugin` runs.
///
/// `T` must be marked `#[derive(ServerRpc)]`; the `ServerRpcMarker` bound
/// enforces this at compile time.
pub fn register_server_rpc<T>(plugin: &NetPlugin, role: RpcRole) -> Option<SenderHandle<T>>
where
    T: ServerRpcMarker,
{
    match role {
        RpcRole::Server => {
            plugin.recv::<T>(RPC_CHANNEL);
            None
        }
        RpcRole::Client => Some(plugin.send::<T>(RPC_CHANNEL)),
    }
}

/// Register a `ClientRpc` type `T`.
///
/// Behaviour depends on `role`:
/// - `RpcRole::Server` -> opens send (server is the producer). Returns a
///   `SenderHandle<T>`.
/// - `RpcRole::Client` -> opens recv. Returns `None`.
pub fn register_client_rpc<T>(plugin: &NetPlugin, role: RpcRole) -> Option<SenderHandle<T>>
where
    T: ClientRpcMarker,
{
    match role {
        RpcRole::Server => Some(plugin.send::<T>(RPC_CHANNEL)),
        RpcRole::Client => {
            plugin.recv::<T>(RPC_CHANNEL);
            None
        }
    }
}

impl RpcPlugin {
    /// Convenience wrapper around the free function with the same name.
    /// Passing `(self, plugin)` is verbose at call sites; this is the
    /// builder-style alternative.
    pub fn register_server_rpc<T>(&self, plugin: &NetPlugin) -> Option<SenderHandle<T>>
    where
        T: ServerRpcMarker,
    {
        register_server_rpc::<T>(plugin, self.role)
    }

    /// Convenience wrapper. See [`Self::register_server_rpc`].
    pub fn register_client_rpc<T>(&self, plugin: &NetPlugin) -> Option<SenderHandle<T>>
    where
        T: ClientRpcMarker,
    {
        register_client_rpc::<T>(plugin, self.role)
    }
}
