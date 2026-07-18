//! Typed sender handle.
//!
//! `Sender<T>: Clone + Send + Sync`. Cheap to clone (shares the queue
//! handle); store in resources, capture in closures, hand to spawned tasks.
//!
//! Encoding happens on the *engine* thread (keeping the hot path on the
//! caller's stack frame); the network thread does no per-message
//! allocation.

use std::marker::PhantomData;

use acacia_core::Resource;

use crate::core::channel::ChannelKind;
use crate::core::codec;
use crate::core::error::NetError;
use crate::core::message::NetMessage;
use crate::core::net::ConnectionId;
use crate::core::runtime::{NetCommand, NetRuntimeHandle};

/// Typed handle for sending `T` to a specific connection.
///
/// Construction is via `NetPlugin::send` / `NetPlugin::bidir`, or via
/// `NetworkSession::open_sender` for late-open composition.
pub struct Sender<T> {
    runtime: NetRuntimeHandle,
    kind: ChannelKind,
    _marker: PhantomData<fn(T)>,
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self {
            runtime: self.runtime.clone(),
            kind: self.kind,
            _marker: PhantomData,
        }
    }
}

// SAFETY: PhantomData<fn(T)> is Send+Sync regardless of T. The handle is
// just a flume sender + a ChannelKind.
unsafe impl<T> Send for Sender<T> {}
unsafe impl<T> Sync for Sender<T> {}

impl<T: NetMessage> Resource for Sender<T> {}

impl<T> Sender<T> {
    pub(crate) fn new(runtime: NetRuntimeHandle, kind: ChannelKind) -> Self {
        Self {
            runtime,
            kind,
            _marker: PhantomData,
        }
    }

    /// The channel kind this sender was opened with.
    pub fn channel(&self) -> ChannelKind {
        self.kind
    }
}

impl<T: NetMessage> Sender<T> {
    /// Send `msg` to `conn`. Returns `NetError::Backpressure` when the
    /// outbound queue is full; the caller decides drop / retry / escalate.
    /// Never blocks.
    pub fn send(&self, conn: ConnectionId, msg: T) -> Result<(), NetError> {
        self.send_ref(conn, &msg)
    }

    pub(crate) fn send_ref(&self, conn: ConnectionId, msg: &T) -> Result<(), NetError> {
        let bytes = codec::encode::<T>(self.kind, msg)?;
        self.runtime.send(NetCommand::Send {
            conn,
            channel: self.kind,
            bytes,
        })
    }

    /// Send `msg` to every currently-known connection.
    ///
    /// **W8.5: promoted from Tentative to Stable.** The dogfood pass (W8)
    /// found that broadcast is the natural editor-sync verb and the
    /// only one for the C# `Network.Broadcast<T>` facade. The placement
    /// on `Sender<T>` stays for now -- a top-level `NetworkSession::broadcast::<T>`
    /// duplicate is W9+ scope.
    pub fn broadcast(&self, msg: T) -> Result<(), NetError> {
        let bytes = codec::encode::<T>(self.kind, &msg)?;
        self.runtime.send(NetCommand::Broadcast {
            channel: self.kind,
            bytes,
        })
    }
}
