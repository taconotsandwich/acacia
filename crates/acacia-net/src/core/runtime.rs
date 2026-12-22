//! Network thread runtime.
//!
//! Owns the dynamic transport lifecycle. The engine thread drives I/O through
//! `NetRuntimeHandle` (typed commands + a bounded flume queue); the network
//! thread drains the command queue and pushes back decoded frames + life-
//! cycle events for the `NetDrainer` to consume in `EarlyUpdate`.
//!
//! The driver is inert until `Start` constructs an endpoint. For test
//! simplicity, it can run on the engine thread. Production `QuicTransport` owns a
//! dedicated tokio runtime; the synchronous `poll` here just drains its
//! flume channels. That keeps this module transport-agnostic.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use flume::{Receiver, Sender as FlumeSender};

use crate::core::auth::ClientData;
use crate::core::channel::ChannelKind;
use crate::core::clock::Instant;
use crate::core::codec::FrameHeader;
#[cfg(test)]
use crate::core::error::NetError;
use crate::core::link::LinkConditions;
use crate::core::message::MessageTypeId;
#[cfg(test)]
use crate::core::message::NetMessage;
use crate::core::net::{ConnectionId, NetEvent, NetStats, SessionGeneration, SessionRole, SessionStatus};
#[cfg(feature = "tap")]
use crate::core::tap::RawInbound;
use crate::core::transport::endpoint::BoundListeners;
use crate::core::transport::{ActiveTransport, EndpointFactory, TransportChoice};

mod budgets;
mod driver;
mod handle;
mod helpers;
mod owner;
#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
mod raw_inbox;

#[cfg(feature = "tap")]
use budgets::TypedWireBudget;
use driver::SimulatedLink;
pub(crate) use owner::create;
#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
use raw_inbox::RawInboxBudget;
#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
pub(crate) use raw_inbox::{RawInboxBuffer, RawInboxQueue};

#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
pub(crate) type RawInboxEntry = (ConnectionId, ChannelKind, Vec<u8>);

#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
#[derive(Default)]
pub(crate) struct RawInboxPush {
    pub(crate) stored: bool,
    pub(crate) messages_dropped: u64,
    pub(crate) bytes_dropped: u64,
}

#[cfg(all(test, feature = "tap"))]
use budgets::TAP_QUEUE_BYTE_CAPACITY;
#[cfg(test)]
use budgets::{
    COMMAND_QUEUE_BYTE_CAPACITY, TYPED_INBOX_BYTE_CAPACITY, TYPED_INBOX_GLOBAL_BYTE_CAPACITY, release_bytes,
    try_reserve_bytes,
};
#[cfg(all(test, feature = "script-bridge"))]
use budgets::{RAW_INBOX_BYTE_CAPACITY_PER_PEER, RAW_INBOX_GLOBAL_BYTE_CAPACITY, RAW_INBOX_QUEUE_CAPACITY_PER_PEER};
#[cfg(test)]
use helpers::bound_event_detail;
#[cfg(all(test, feature = "tap"))]
use helpers::push_bounded_tap;
#[cfg(test)]
use owner::create_shared;

/// One-shot commands the engine thread issues to the network thread.
pub(crate) enum NetCommand {
    Start {
        generation: SessionGeneration,
        role: SessionRole,
        addr: SocketAddr,
        client_conn: Option<ConnectionId>,
        transport: Option<Box<TransportChoice>>,
        /// Authority callers may request acknowledgement after the local
        /// endpoint has either bound successfully or failed. Client starts
        /// never wait for this channel because dialing remains asynchronous.
        acknowledgement: Option<FlumeSender<Result<(), String>>>,
    },
    Stop(SessionGeneration),
    /// Connect to `addr`. The engine pre-allocated `eng_id`; the driver
    /// maps it to the transport-side connection id when the underlying
    /// `Transport::connect` completes.
    Connect {
        eng_id: ConnectionId,
        addr: SocketAddr,
    },
    /// W8.5 fix A5: cancel a previously-issued `Connect` that has not yet
    /// produced a transport-level connection. If the connection has
    /// already established, this is a no-op (use `Disconnect` instead).
    CancelConnect(ConnectionId),
    Disconnect(ConnectionId),
    /// Simulate these conditions for the messages queued behind this command.
    SetLinkConditions(LinkConditions),
    Send {
        conn: ConnectionId,
        channel: ChannelKind,
        bytes: Bytes,
    },
    Broadcast {
        channel: ChannelKind,
        bytes: Bytes,
    },
}

impl NetCommand {
    fn queued_bytes(&self) -> usize {
        match self {
            Self::Send { bytes, .. } | Self::Broadcast { bytes, .. } => bytes.len(),
            Self::Start { .. }
            | Self::Stop(_)
            | Self::Connect { .. }
            | Self::CancelConnect(_)
            | Self::Disconnect(_)
            | Self::SetLinkConditions(_) => 0,
        }
    }
}

/// Type-erased decoder: pops a `NetIncoming<T>` into the appropriate
/// `NetInbox<T>` shared queue. Registered per-`T` when the engine calls
/// `NetSession::open_recv` (or via the plugin builder).
type DecoderFn = Arc<dyn Fn(ConnectionId, ChannelKind, &FrameHeader, &[u8]) -> DecodeOutcome + Send + Sync + 'static>;

pub(crate) enum DecodeOutcome {
    Routed,
    DecodeError,
    Dropped,
}

/// Handle the engine thread holds. Cheap to clone.
#[derive(Clone)]
pub(crate) struct NetRuntimeHandle {
    inner: Arc<RuntimeShared>,
}

/// The session's status and what it listens on, behind one lock so that a
/// reader never pairs one generation's status with another's endpoints.
#[derive(Default)]
struct SessionRecord {
    status: SessionStatus,
    /// Describes the session only while `status` says it is listening.
    bound: BoundListeners,
}

pub(crate) struct RuntimeShared {
    cmd_tx: FlumeSender<NetCommand>,
    shutdown_requested: AtomicBool,
    pub(crate) decoders: Mutex<HashMap<MessageTypeId, DecoderFn>>,
    inboxes: Mutex<HashMap<MessageTypeId, ErasedInboxHandle>>,
    /// Parallel per-`MessageTypeId` raw-bytes inboxes. Populated by the C
    /// ABI when a C# message type is registered. The driver pushes the
    /// frame payload into the matching raw queue *in addition* to (or
    /// instead of, depending on which is registered) the typed decoder.
    /// Decoupling avoids forcing Rust-side monomorphisation for C# types.
    #[cfg(any(feature = "script-bridge", feature = "script-replication"))]
    pub(crate) raw_inboxes: Mutex<HashMap<MessageTypeId, RawInboxQueue>>,
    command_bytes: AtomicUsize,
    typed_inbox_bytes: Arc<AtomicUsize>,
    #[cfg(any(feature = "script-bridge", feature = "script-replication"))]
    raw_inbox_budget: Arc<RawInboxBudget>,
    /// Engine-facing lifecycle queue drained into ECS events in EarlyUpdate.
    pub(crate) event_buffer: Mutex<VecDeque<NetEvent>>,
    /// Generation-scoped overflow counter. Resets when a new session
    /// start command is applied and remains observable after stop.
    pub(crate) engine_events_dropped: std::sync::atomic::AtomicU64,
    pub(crate) stats: Mutex<NetStats>,
    session: Mutex<SessionRecord>,
    /// Server-issued identity for this client, expressed in the authority's
    /// connection-id namespace. Zero means the assignment handshake has not
    /// completed or this endpoint is not a client.
    pub(crate) authoritative_client_id: AtomicU64,
    /// Server-side authenticated principal metadata keyed by the public
    /// engine connection id. Entries are installed before Connected is
    /// published and removed before Disconnected is published.
    pub(crate) authenticated_clients: Mutex<HashMap<ConnectionId, ClientData>>,
    /// Atomic engine-side connection-id allocator. Shared with the driver
    /// so `NetSession::connect` can return a `ConnectionId` synchronously.
    pub(crate) next_engine_id: std::sync::atomic::AtomicU64,
    #[cfg(feature = "tap")]
    pub(crate) tap: Mutex<Option<Arc<Mutex<std::collections::VecDeque<RawInbound>>>>>,
    #[cfg(feature = "tap")]
    tap_budget: Mutex<TypedWireBudget>,
}

/// Type-erased handle to a `NetInbox<T>` (we hand decoders an erased
/// closure that already knows the concrete `T`).
struct ErasedInboxHandle {
    sync_budget: Arc<dyn Fn() + Send + Sync + 'static>,
}

/// Driver loop: owns the transport. Runs on the network thread. Each
/// `pump` call drains the command queue, polls the transport, and feeds
/// decoded payloads into the appropriate inbox queues.
pub(crate) struct NetDriver {
    factory: EndpointFactory,
    transport: Option<ActiveTransport>,
    /// Stands between the driver and `transport` while a session simulates
    /// link conditions.
    link: Option<SimulatedLink>,
    /// Map engine-side `ConnectionId` <-> transport-side opaque ids.
    eng_to_tport: HashMap<ConnectionId, u64>,
    tport_to_eng: HashMap<u64, ConnectionId>,
    cmd_rx: Receiver<NetCommand>,
    shared: Arc<RuntimeShared>,
    active_generation: Option<SessionGeneration>,
    /// Initial upstream link for a client session. Only this authenticated
    /// authority may assign the local authoritative client identity.
    client_authority_conn: Option<ConnectionId>,
    /// A client transport has completed TLS and application authentication,
    /// but is not public until the authority's identity assignment arrives.
    pending_client_connected: Option<(ConnectionId, std::net::SocketAddr)>,
    /// W8.5 fix A5: engine-side connection ids that have been issued by
    /// `Connect` but not yet established. If `CancelConnect` arrives
    /// before the transport completes the handshake, the entry is
    /// removed and the eventual `TransportEvent::Connected` is ignored
    /// (the transport-level connection is then disconnected).
    pending_connects: std::collections::HashSet<ConnectionId>,
    /// Cancelled engine ids whose transport-level connection has not yet
    /// produced an event. Used to disconnect the resulting transport
    /// connection when it eventually arrives.
    ///
    /// W9 S-H4: entries are TTL-evicted after [`CANCELLED_CONNECT_TTL`]
    /// to bound memory growth if `cancel_connect` is called for ids the
    /// driver never observed (a buggy or hostile caller looping the FFI
    /// can otherwise grow this set without limit). Each entry carries
    /// its insertion `Instant`; the next `pump` drops expired entries.
    cancelled_connects: HashMap<ConnectionId, Instant>,
}

/// W9 S-H4: TTL for `cancelled_connects` entries. 60 seconds is long
/// enough that a slow QUIC handshake (the legitimate use-case) will
/// complete and prune the entry naturally; spurious cancels do not
/// accumulate.
const CANCELLED_CONNECT_TTL: Duration = Duration::from_secs(60);

enum RuntimeExecution {
    Local(Mutex<Option<Box<dyn FnMut() -> bool + Send>>>),
    Background(Mutex<Option<std::thread::JoinHandle<()>>>),
}

/// Owns the driver execution context and guarantees an idempotent shutdown.
pub(crate) struct RuntimeOwner {
    shared: Arc<RuntimeShared>,
    execution: RuntimeExecution,
    shutdown_result: OnceLock<Result<(), String>>,
    shutdown_failure_observed: AtomicBool,
}

/// Internal type used by the driver's address book; exported because
/// `NetCommand` references it.
type _NetCommandType = NetCommand;

impl std::fmt::Debug for NetCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetCommand::Start {
                generation, role, addr, ..
            } => write!(f, "Start({generation:?}, {role:?}, {addr})"),
            NetCommand::Stop(generation) => write!(f, "Stop({generation:?})"),
            NetCommand::Connect { addr, .. } => write!(f, "Connect({addr})"),
            NetCommand::CancelConnect(c) => write!(f, "CancelConnect({c:?})"),
            NetCommand::Disconnect(c) => write!(f, "Disconnect({c:?})"),
            NetCommand::SetLinkConditions(conditions) => write!(f, "SetLinkConditions({conditions:?})"),
            NetCommand::Send { conn, channel, bytes } => {
                write!(f, "Send(conn={conn:?}, ch={channel:?}, {} bytes)", bytes.len())
            }
            NetCommand::Broadcast { channel, bytes } => {
                write!(f, "Broadcast(ch={channel:?}, {} bytes)", bytes.len())
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/core/runtime/mod.rs"]
mod tests;
