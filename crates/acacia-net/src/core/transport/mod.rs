//! Transport trait and concrete implementations.
//!
//! Three transports ship, isolated behind the trait:
//! - `quic::QuicTransport` -- default. Real `quinn` 0.11.
//! - `loopback::LoopbackTransport` -- in-memory, for tests.
//! - `RawUdpTransport` (feature = "raw-udp") -- stubbed in W3. The trait
//!   admits it; the impl lands later.
//!
//! `poll` is called by the network thread's run loop. The transport reports
//! `Connected`, `Disconnected`, and `Received` events through
//! `TransportContext`. Reliability and ordering live above the trait so
//! transports without native support can be wrapped.

use std::fmt::Debug;
use std::hash::Hash;
use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use thiserror::Error;

use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;

pub mod loopback;
pub mod quic;
#[cfg(feature = "raw-udp")]
pub mod raw_udp;

/// Errors a `Transport` can emit on a send call.
#[derive(Debug, Error)]
pub enum TransportError {
    #[error("connection {0:?} not found")]
    UnknownConnection(String),
    #[error("transport queue full")]
    Backpressure,
    #[error("transport closed")]
    Closed,
    #[error("other: {0}")]
    Other(String),
}

/// Events the transport drives upward via `TransportContext`.
#[derive(Debug)]
pub enum TransportEvent<C> {
    Connected {
        conn: C,
        addr: SocketAddr,
    },
    Disconnected {
        conn: C,
        reason: DisconnectReason,
    },
    Received {
        conn: C,
        channel: ChannelKind,
        bytes: Bytes,
    },
}

/// Sink the transport drives during `poll`.
pub struct TransportContext<'a, C> {
    pub(crate) events: &'a mut Vec<TransportEvent<C>>,
    pub(crate) timeout: Duration,
}

impl<'a, C> TransportContext<'a, C> {
    pub fn new(events: &'a mut Vec<TransportEvent<C>>, timeout: Duration) -> Self {
        Self { events, timeout }
    }

    pub fn push(&mut self, ev: TransportEvent<C>) {
        self.events.push(ev);
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

/// Wire-level transport. Implementations live in `loopback`, `quic`, and
/// (eventually) `raw_udp` submodules.
pub trait Transport: Send + 'static {
    type ConnectionId: Copy + Eq + Hash + Send + Sync + Debug + 'static;

    /// Drive the transport one tick. The transport pushes any
    /// connected/disconnected/received events into `ctx` and otherwise
    /// progresses internal I/O.
    fn poll(&mut self, ctx: &mut TransportContext<Self::ConnectionId>);

    fn send(
        &mut self,
        conn: Self::ConnectionId,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError>;

    fn disconnect(&mut self, conn: Self::ConnectionId);

    /// Initiate an outbound connection. The semantics of `addr` is
    /// transport-defined (TCP/UDP address for QUIC; fabric address for
    /// loopback).
    fn connect(&mut self, addr: SocketAddr) -> Result<Self::ConnectionId, TransportError>;
}
