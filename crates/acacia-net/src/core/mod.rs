//! `acacia-net` core: transport, channels, messages, plugin, runtime.
//!
//! The `core/` module is ECS-free in the sense that it depends only on
//! `acacia-app::Plugin` and `acacia-ecs::{Resource, Event}` (which are the
//! engine-integration primitives). Game-layer concepts (replication,
//! prediction, interest, authority, rpc) live in sibling modules behind
//! Cargo features and are not visible from here.

pub mod auth;
pub mod channel;
pub(crate) mod clock;
pub mod codec;
pub mod error;
pub mod join_ticket;
#[cfg(any(feature = "quic", feature = "websocket"))]
mod launch;
pub mod limits;
mod link;
pub mod message;
pub mod net;
pub mod net_serializable;
pub mod plugin;
pub mod runtime;
pub mod sender;
#[cfg(feature = "tap")]
pub mod tap;
pub mod transport;
pub mod wire;
