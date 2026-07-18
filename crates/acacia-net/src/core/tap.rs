//! Parallel untyped receive surface (feature = "tap").
//!
//! `RawTap` is a separate `Res<RawTap>` resource, *not* a method on `NetworkSession`.
//! Stable-tier invariant: putting it on `NetworkSession` invites gameplay misuse;
//! keeping it on its own resource keeps it discoverable for inspector code
//! and invisible to gameplay (5h §Raw Tap).
//!
//! Per-frame overhead of cloning every received frame into the tap buffer
//! is only paid when the feature is on -- which is why this entire module
//! is gated behind `#[cfg(feature = "tap")]`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use acacia_core::Resource;
use bytes::Bytes;

use crate::core::channel::ChannelKind;
use crate::core::message::MessageTypeId;
use crate::core::net::ConnectionId;

/// One untyped inbound frame.
#[derive(Debug, Clone)]
pub struct RawInbound {
    pub from: ConnectionId,
    pub type_id: MessageTypeId,
    pub channel: ChannelKind,
    pub bytes: Bytes,
}

/// Untyped tap. Drain per-frame from inspector / replay / middleware
/// systems.
pub struct RawTap {
    queue: Arc<Mutex<VecDeque<RawInbound>>>,
}

impl Resource for RawTap {}

impl RawTap {
    pub(crate) fn new() -> Self {
        Self {
            queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub(crate) fn handle(&self) -> Arc<Mutex<VecDeque<RawInbound>>> {
        self.queue.clone()
    }

    /// Drain everything received since the previous call.
    pub fn drain(&self) -> Vec<RawInbound> {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }
}
