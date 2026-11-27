use std::any::TypeId;

use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::message::{MessageTypeId, NetInbox, NetMessage};
use crate::core::runtime::NetCommand;
#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
use crate::core::runtime::RawInboxQueue;
use crate::core::sender::Sender;

use super::{ConnectionId, NetworkSession, Registration, encode_raw_frame};

impl NetworkSession {
    /// Open an outbound sender for type `T` on the given channel kind.
    ///
    /// Late-open is the plugin-composition path: plugins that add their own
    /// messages call this after `NetPlugin::build`. Returns
    /// `NetError::Conflict` if `T` was already opened with a different
    /// kind.
    pub fn open_sender<T: NetMessage>(&self, kind: ChannelKind) -> Result<Sender<T>, NetError> {
        self.register(TypeId::of::<T>(), T::type_id(), kind, true, false)?;
        Ok(Sender::new(self.runtime.clone(), kind))
    }

    /// Open the single-consumer inbox for `T` after the session is installed.
    /// The caller owns and drains it; registering a second receiver conflicts.
    pub fn open_recv<T: NetMessage>(&self, kind: ChannelKind) -> Result<NetInbox<T>, NetError> {
        self.register(TypeId::of::<T>(), T::type_id(), kind, false, true)?;
        let _registration = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.runtime.has_inbox(T::type_id()) {
            return Err(NetError::Conflict);
        }
        let inbox = NetInbox::new();
        self.runtime.attach_inbox::<T>(inbox.handle());
        Ok(inbox)
    }

    pub(crate) fn register(
        &self,
        rust_id: TypeId,
        wire_id: MessageTypeId,
        kind: ChannelKind,
        want_sender: bool,
        want_recv: bool,
    ) -> Result<(), NetError> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st
            .by_wire_type
            .get(&wire_id)
            .is_some_and(|registered| *registered != rust_id)
        {
            return Err(NetError::Conflict);
        }
        // Cross-namespace conflict: another registration (typed or raw)
        // already pinned this wire id to a different channel.
        if let Some(existing) = st.by_wire_channel.get(&wire_id)
            && *existing != kind
        {
            return Err(NetError::Conflict);
        }
        match st.by_rust_type.get_mut(&rust_id) {
            Some(existing) => {
                if existing.kind != kind || (want_recv && existing.has_recv) {
                    return Err(NetError::Conflict);
                }
                if want_sender {
                    existing.has_sender = true;
                }
                if want_recv {
                    existing.has_recv = true;
                }
            }
            None => {
                st.by_rust_type.insert(
                    rust_id,
                    Registration {
                        kind,
                        has_sender: want_sender,
                        has_recv: want_recv,
                    },
                );
                st.by_wire_type.insert(wire_id, rust_id);
            }
        }
        st.by_wire_channel.insert(wire_id, kind);
        Ok(())
    }

    /// Raw-namespace counterpart of [`NetworkSession::register`]. Used by the C ABI
    /// for C# types that have no Rust `T`. Only the `by_wire_channel`
    /// map is touched; `by_rust_type` is reserved for typed
    /// registrations.
    pub(crate) fn register_raw_wire(
        &self,
        wire_id: MessageTypeId,
        kind: ChannelKind,
    ) -> Result<(), NetError> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = st.by_wire_channel.get(&wire_id)
            && *existing != kind
        {
            return Err(NetError::Conflict);
        }
        st.by_wire_channel.insert(wire_id, kind);
        Ok(())
    }

    /// Send a pre-encoded payload addressed to `type_id`/`channel`.
    ///
    /// The C ABI uses this so C# code can ship postcard bytes its source
    /// generator produced without any Rust-side `T`. The caller must have
    /// previously called [`NetworkSession::register_raw_send`] (or
    /// [`NetworkSession::register_raw_recv`]) with the same `(type_id, channel)`
    /// pair so the channel-kind conflict detector and Rust-side wire
    /// registrations stay coherent.
    ///
    /// Frame layout matches [`crate::core::codec`] exactly so a peer
    /// using the typed `Sender<T>` decodes interchangeably with one using
    /// `send_raw`.
    pub fn send_raw(
        &self,
        conn: ConnectionId,
        type_id: MessageTypeId,
        channel: ChannelKind,
        payload: &[u8],
    ) -> Result<(), NetError> {
        let bytes = encode_raw_frame(type_id, channel, payload)?;
        self.runtime.send(NetCommand::Send {
            conn,
            channel,
            bytes,
        })
    }

    /// Broadcast variant of [`NetworkSession::send_raw`].
    pub fn broadcast_raw(
        &self,
        type_id: MessageTypeId,
        channel: ChannelKind,
        payload: &[u8],
    ) -> Result<(), NetError> {
        let bytes = encode_raw_frame(type_id, channel, payload)?;
        self.runtime.send(NetCommand::Broadcast { channel, bytes })
    }

    /// Register a raw-bytes outbound message keyed by `MessageTypeId`.
    /// The C ABI calls this when a C# `[NetMessage]` is registered for
    /// sending. Updates the channel-conflict map on the `NetworkSession` resource
    /// so a subsequent typed `open_sender::<T>` with the same id + a
    /// different channel kind fails with `NetError::Conflict`.
    pub fn register_raw_send(
        &self,
        type_id: MessageTypeId,
        channel: ChannelKind,
    ) -> Result<(), NetError> {
        self.register_raw_wire(type_id, channel)
    }

    /// Register a raw-bytes inbound inbox keyed by `MessageTypeId`.
    /// Returns a shared queue handle the C ABI can drain on each tick.
    ///
    /// The queue stores `(from, channel, payload_bytes)` triples in
    /// receive order. Drain semantics match [`crate::NetInbox`]: a single
    /// consumer per type.
    #[cfg(any(feature = "script-bridge", feature = "script-replication"))]
    pub(crate) fn register_raw_recv(
        &self,
        type_id: MessageTypeId,
        channel: ChannelKind,
    ) -> Result<RawInboxQueue, NetError> {
        self.register_raw_wire(type_id, channel)?;
        let _registration = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.runtime.has_inbox(type_id) {
            return Err(NetError::Conflict);
        }
        let queue = self.runtime.new_raw_inbox();
        self.runtime.attach_raw_inbox(type_id, queue.clone());
        Ok(queue)
    }

    /// True if any inbox (typed or raw) is currently registered for
    /// `type_id`. Used by the C ABI to short-circuit double-registration.
    #[cfg(feature = "script-bridge")]
    pub fn has_raw_inbox(&self, type_id: MessageTypeId) -> bool {
        self.runtime.has_inbox(type_id)
    }
}
