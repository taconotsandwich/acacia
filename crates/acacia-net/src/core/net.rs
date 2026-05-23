//! The `Net` resource and lifecycle events.
//!
//! `Net` is the engine-thread handle for the network thread. Game systems
//! call `net.listen`, `net.connect`, `net.disconnect`, and (for plugin
//! composition) `net.open_sender::<T>` / `net.open_recv::<T>`. The actual
//! I/O happens on the network thread, which `Net` communicates with via a
//! flume queue.

use std::any::TypeId;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use acacia_core::Resource;
use acacia_ecs::event::Event;

use crate::core::channel::ChannelKind;
use crate::core::error::{DisconnectReason, NetError};
use crate::core::message::{MessageTypeId, NetMessage};
use crate::core::runtime::{NetCommand, NetRuntimeHandle};
use crate::core::sender::Sender;

/// Opaque, copyable handle for a remote endpoint. The wire identifier is
/// transport-defined; the engine surface only sees `ConnectionId(u64)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConnectionId(pub u64);

/// Lifecycle events for connections.
#[derive(Debug, Clone)]
pub enum NetEvent {
    Connected {
        conn: ConnectionId,
        addr: SocketAddr,
    },
    Disconnected {
        conn: ConnectionId,
        reason: DisconnectReason,
    },
    Error {
        conn: Option<ConnectionId>,
        error: String,
    },
}

impl Event for NetEvent {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Registration {
    kind: ChannelKind,
    has_sender: bool,
    has_recv: bool,
}

#[derive(Default)]
pub(crate) struct NetState {
    /// Per-type wire registrations. Keyed by `MessageTypeId` so the
    /// network thread can dispatch incoming payloads. Mirrored by
    /// `by_type_id` for type-erased lookups.
    by_rust_type: HashMap<TypeId, Registration>,
    by_wire_type: HashMap<MessageTypeId, TypeId>,
    /// All currently-known connections.
    connections: Vec<ConnectionId>,
}

/// Engine-facing handle for the network.
pub struct Net {
    pub(crate) state: Arc<Mutex<NetState>>,
    pub(crate) runtime: NetRuntimeHandle,
}

impl Resource for Net {}

impl Net {
    pub(crate) fn new(runtime: NetRuntimeHandle) -> Self {
        Self {
            state: Arc::new(Mutex::new(NetState::default())),
            runtime,
        }
    }

    /// Start listening on `addr`. Returns immediately; readiness surfaces
    /// as `NetEvent::Error` (failed) or implicitly via subsequent
    /// `Connected` events.
    pub fn listen(&self, addr: SocketAddr) -> Result<(), NetError> {
        self.runtime.send(NetCommand::Listen(addr))
    }

    /// Initiate a connection to `addr`. Returns a `ConnectionId` immediately
    /// (the actual handshake completes asynchronously and surfaces as
    /// `NetEvent::Connected`).
    pub fn connect(&self, addr: SocketAddr) -> Result<ConnectionId, NetError> {
        self.runtime.connect(addr)
    }

    /// Close a connection. `NetEvent::Disconnected` follows.
    pub fn disconnect(&self, conn: ConnectionId) {
        let _ = self.runtime.send(NetCommand::Disconnect(conn));
    }

    /// Snapshot of currently-known connections.
    pub fn connections(&self) -> Vec<ConnectionId> {
        self.state
            .lock()
            .expect("net state poisoned")
            .connections
            .clone()
    }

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

    /// Declare that this app receives messages of type `T` on the given
    /// channel kind. Inbound messages are surfaced via `Res<NetInbox<T>>`.
    ///
    /// **W3 limitation:** this records the registration on the `Net`
    /// resource so conflict detection works, but it does NOT install the
    /// `NetInbox<T>` resource into the `World` (this method has no `&mut
    /// World`). Use `NetPlugin::recv::<T>()` at plugin construction to get
    /// a working inbox. Late-open of recv-only types is a W4 follow-up
    /// once a plugin-composition use case lands.
    pub fn open_recv<T: NetMessage>(&self, kind: ChannelKind) -> Result<(), NetError> {
        self.register(TypeId::of::<T>(), T::type_id(), kind, false, true)?;
        // The runtime would also need a decoder closure for T -- which
        // requires the inbox storage, see W4.
        let _ = self.runtime.register_decoder::<T>();
        Ok(())
    }

    pub(crate) fn register(
        &self,
        rust_id: TypeId,
        wire_id: MessageTypeId,
        kind: ChannelKind,
        want_sender: bool,
        want_recv: bool,
    ) -> Result<(), NetError> {
        let mut st = self.state.lock().expect("net state poisoned");
        match st.by_rust_type.get_mut(&rust_id) {
            Some(existing) => {
                if existing.kind != kind {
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
        Ok(())
    }

    pub(crate) fn record_connection(&self, conn: ConnectionId) {
        let mut st = self.state.lock().expect("net state poisoned");
        if !st.connections.contains(&conn) {
            st.connections.push(conn);
        }
    }

    pub(crate) fn forget_connection(&self, conn: ConnectionId) {
        let mut st = self.state.lock().expect("net state poisoned");
        st.connections.retain(|c| *c != conn);
    }
}
