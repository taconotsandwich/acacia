//! The simulated link between the driver and its transport.
//!
//! The driver has a [`SimulatedLink`] only while a session simulates latency,
//! jitter or loss, or while messages it delayed still wait. Every message then
//! waits here until it is due, in both directions.

use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_core::random::{split_mix64_mix, unit_f32_open0_closed1};
use bytes::Bytes;

use crate::core::channel::ChannelKind;
use crate::core::clock::Instant;
use crate::core::codec;
use crate::core::error::DisconnectReason;
use crate::core::link::LinkConditions;
use crate::core::message::MessageTypeId;
use crate::core::transport::{TransportError, TransportEvent};

use super::super::NetDriver;
use super::super::budgets::LINK_QUEUE_BYTE_CAPACITY;

/// When a message goes on. The number of messages queued before it orders the
/// ones that are due together.
type Due = (Instant, u64);

/// What a waiting message takes besides its bytes. The nodes of the tree it
/// waits in are at least about half full.
const WAITING_OVERHEAD_BYTES: usize = 2 * std::mem::size_of::<(Due, Message)>();

struct Message {
    /// The transport's id of the connection.
    conn: u64,
    channel: ChannelKind,
    bytes: Bytes,
}

/// Messages of one connection that arrive in the order they were sent in.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Sequence {
    /// The control frames, which every later message of the connection waits
    /// for on any channel: a client ends a connection whose first message is
    /// not its identity assignment.
    Control,
    /// The messages of one type on the ordered channel.
    Type(MessageTypeId),
}

impl Message {
    fn sequence(&self) -> Option<Sequence> {
        let header = codec::try_decode_frame(&mut self.bytes.clone()).ok()??.header;
        if header.is_internal_control() {
            return Some(Sequence::Control);
        }
        (self.channel == ChannelKind::ReliableOrdered).then_some(Sequence::Type(header.type_id))
    }

    fn waiting_bytes(&self) -> usize {
        self.bytes.len() + WAITING_OVERHEAD_BYTES
    }
}

/// The messages of one direction that are not due yet.
#[derive(Default)]
struct WaitingMessages {
    messages: BTreeMap<Due, Message>,
    /// What [`Message::waiting_bytes`] adds up to.
    bytes: usize,
    queued: u64,
    /// When the last message of each sequence is due.
    sequences: HashMap<(u64, Sequence), Instant>,
}

impl WaitingMessages {
    /// Queue a message that is due at `arrival`, or with the last message it
    /// has to follow when that one is due later.
    fn push(&mut self, message: Message, arrival: Instant) {
        let sequence = message.sequence();
        let due = [Some(Sequence::Control), sequence]
            .into_iter()
            .flatten()
            .filter_map(|sequence| self.sequences.get(&(message.conn, sequence)).copied())
            .fold(arrival, Instant::max);
        if let Some(sequence) = sequence {
            self.sequences.insert((message.conn, sequence), due);
        }
        self.queued += 1;
        self.insert((due, self.queued), message);
    }

    fn insert(&mut self, due: Due, message: Message) {
        self.bytes += message.waiting_bytes();
        self.messages.insert(due, message);
    }

    /// Whether `message` can wait here too without passing the limit.
    fn has_room_for(&self, message: &Message) -> bool {
        self.bytes + message.waiting_bytes() <= LINK_QUEUE_BYTE_CAPACITY
    }

    /// Take the next message that is due. While more waits than the limit
    /// allows, the message that is due first counts as due.
    fn pop(&mut self, now: Instant) -> Option<(Due, Message)> {
        let first = self.messages.first_entry()?;
        if first.key().0 > now && self.bytes <= LINK_QUEUE_BYTE_CAPACITY {
            return None;
        }
        let (due, message) = first.remove_entry();
        self.bytes -= message.waiting_bytes();
        Some((due, message))
    }

    fn holds(&self, conn: u64) -> bool {
        self.messages.values().any(|message| message.conn == conn)
    }

    fn drop_connection(&mut self, conn: u64) {
        self.sequences.retain(|(owner, _), _| *owner != conn);
        self.messages.retain(|_, message| message.conn != conn);
        self.bytes = self.messages.values().map(Message::waiting_bytes).sum();
    }

    /// Drop the sequences that no later message has to wait for.
    fn drop_past_sequences(&mut self, now: Instant) {
        self.sequences.retain(|_, due| *due > now);
    }
}

pub(crate) struct SimulatedLink {
    conditions: LinkConditions,
    /// The random numbers are a function of `seed` and of how many were drawn.
    seed: u64,
    draws: u64,
    outbound: WaitingMessages,
    inbound: WaitingMessages,
    /// The connections that ended, until the messages received before that
    /// have gone on.
    ended: HashMap<u64, DisconnectReason>,
}

impl SimulatedLink {
    fn new(conditions: LinkConditions, seed: u64) -> Self {
        Self {
            conditions,
            seed,
            draws: 0,
            outbound: WaitingMessages::default(),
            inbound: WaitingMessages::default(),
            ended: HashMap::new(),
        }
    }

    /// A random number above 0 and up to 1.
    fn random(&mut self) -> f32 {
        self.draws += 1;
        unit_f32_open0_closed1(split_mix64_mix(self.seed, self.draws))
    }

    /// How many attempts to deliver a message fail before one succeeds.
    ///
    /// With the loss as a fraction `p`, at least `n` attempts fail with the
    /// probability `p^n`. One random number gives that count at any loss, while
    /// a draw per attempt would take millions of draws near 100 percent.
    fn failed_attempts(&mut self) -> u32 {
        let loss = self.conditions.loss_percent / 100.0;
        (self.random().ln() / loss.ln()) as u32
    }

    /// When a message that sets out at `now` arrives, or `None` when it is
    /// lost. A reliable message is sent again after each failed attempt, which
    /// the sender notices one round trip later.
    fn arrival(&mut self, now: Instant, channel: ChannelKind) -> Option<Instant> {
        let failed_attempts = self.failed_attempts();
        if channel == ChannelKind::Unreliable && failed_attempts > 0 {
            return None;
        }
        let LinkConditions { latency, jitter, .. } = self.conditions;
        let delay = (latency + jitter.mul_f64(2.0 * f64::from(self.random()))).saturating_sub(jitter);
        Some(now + delay + latency * 2 * failed_attempts)
    }

    /// Queue a message for the transport. A connection that ended takes every
    /// message and delivers none: the session has not heard of its end yet.
    fn send(&mut self, now: Instant, message: Message) -> Result<(), TransportError> {
        if self.ended.contains_key(&message.conn) {
            return Ok(());
        }
        if !self.outbound.has_room_for(&message) {
            return Err(TransportError::Backpressure);
        }
        if let Some(arrival) = self.arrival(now, message.channel) {
            self.outbound.push(message, arrival);
        }
        Ok(())
    }

    /// Hand the messages that are due to `transmit`, and return the ones it
    /// refused with their connection.
    ///
    /// Messages that waited for one another are due together and can be more
    /// than a transport's queue takes at once. A reliable message that finds no
    /// room waits for the next call, and so does what follows it on its
    /// connection.
    fn transmit_due(
        &mut self,
        now: Instant,
        mut transmit: impl FnMut(&Message) -> Result<(), TransportError>,
    ) -> Vec<(u64, TransportError)> {
        let mut refused = Vec::new();
        let mut full = HashSet::new();
        let mut waiting = Vec::new();
        while let Some((due, message)) = self.outbound.pop(now) {
            if full.contains(&message.conn) {
                waiting.push((due, message));
                continue;
            }
            match transmit(&message) {
                Ok(()) => {}
                Err(TransportError::Backpressure) if message.channel != ChannelKind::Unreliable => {
                    full.insert(message.conn);
                    waiting.push((due, message));
                }
                Err(error) => refused.push((message.conn, error)),
            }
        }
        for (due, message) in waiting {
            self.outbound.insert(due, message);
        }
        self.outbound.drop_past_sequences(now);
        refused
    }

    /// Queue what the transport reports, and return what the session hears of
    /// now: each new connection, the messages that are due, and the end of each
    /// connection that has no message left.
    fn receive(&mut self, now: Instant, events: Vec<TransportEvent<u64>>) -> Vec<TransportEvent<u64>> {
        let mut heard = Vec::new();
        for event in events {
            match event {
                TransportEvent::Connected { .. } => heard.push(event),
                TransportEvent::Received { conn, channel, bytes } => {
                    if let Some(arrival) = self.arrival(now, channel) {
                        self.inbound.push(Message { conn, channel, bytes }, arrival);
                    }
                }
                TransportEvent::Disconnected { conn, reason } => {
                    self.outbound.drop_connection(conn);
                    if reason == DisconnectReason::LocalClose {
                        self.inbound.drop_connection(conn);
                    }
                    self.ended.insert(conn, reason);
                }
            }
        }
        while let Some((_, Message { conn, channel, bytes })) = self.inbound.pop(now) {
            heard.push(TransportEvent::Received { conn, channel, bytes });
        }
        self.inbound.drop_past_sequences(now);
        let ended = self.ended.extract_if(|conn, _| !self.inbound.holds(*conn));
        heard.extend(ended.map(|(conn, reason)| TransportEvent::Disconnected { conn, reason }));
        heard
    }

    /// Drop every message that waits for a connection this side ends.
    fn drop_connection(&mut self, conn: u64) {
        self.outbound.drop_connection(conn);
        self.inbound.drop_connection(conn);
    }

    /// Whether the link changes nothing any more: no condition is set, and
    /// every message has gone on.
    fn is_done(&self) -> bool {
        self.conditions == LinkConditions::default()
            && self.outbound.messages.is_empty()
            && self.inbound.messages.is_empty()
    }
}

impl NetDriver {
    /// Simulate `conditions` for the messages queued from now on. The ones that
    /// wait keep the time they are due at. The conditions end with the session,
    /// so they change nothing while none is active.
    pub(super) fn set_link_conditions(&mut self, conditions: LinkConditions) {
        if let Some(link) = self.link.as_mut() {
            link.conditions = conditions;
        } else if self.transport.is_some() && conditions != LinkConditions::default() {
            let (seed, _) = uuid::Uuid::new_v4().as_u64_pair();
            self.link = Some(SimulatedLink::new(conditions, seed));
        }
    }

    pub(super) fn transmit(
        &mut self,
        now: Instant,
        conn: u64,
        channel: ChannelKind,
        bytes: Bytes,
    ) -> Result<(), TransportError> {
        let transport = self.transport.as_mut().ok_or(TransportError::Closed)?;
        match self.link.as_mut() {
            Some(link) => link.send(now, Message { conn, channel, bytes }),
            None => transport.send(conn, channel, bytes),
        }
    }

    /// Give the transport the delayed messages that are due.
    pub(super) fn transmit_due(&mut self, now: Instant) {
        let (Some(link), Some(transport)) = (self.link.as_mut(), self.transport.as_mut()) else {
            return;
        };
        let refused = link.transmit_due(now, |message| {
            transport.send(message.conn, message.channel, message.bytes.clone())
        });
        for (conn, error) in refused {
            self.report_error(self.tport_to_eng.get(&conn).copied(), error);
        }
    }

    /// Pass the transport's events through the link, and return the ones the
    /// session hears of now.
    pub(super) fn receive_due(&mut self, now: Instant, events: Vec<TransportEvent<u64>>) -> Vec<TransportEvent<u64>> {
        let Some(link) = self.link.as_mut() else {
            return events;
        };
        let heard = link.receive(now, events);
        if link.is_done() {
            self.link = None;
        }
        heard
    }

    /// End a transport connection and drop the messages that wait for it.
    pub(super) fn close_transport_connection(&mut self, conn: u64) {
        if let Some(transport) = self.transport.as_mut() {
            transport.disconnect(conn);
        }
        if let Some(link) = self.link.as_mut() {
            link.drop_connection(conn);
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/core/runtime/driver/link/mod.rs"]
mod tests;
