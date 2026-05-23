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

#[cfg(feature = "tap")]
pub use crate::core::tap::{RawInbound, RawTap};

// Re-export the derive so users can write `#[derive(NetMessage)]`.
// The derive and the trait share a name; this is intentional and mirrors how
// `serde::Serialize` works.
pub use acacia_net_derive::NetMessage;
