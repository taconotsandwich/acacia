use std::time::Duration;

use super::ChannelKind::{ReliableOrdered, ReliableUnordered, Unreliable};
use super::*;
use crate::core::limits::MAX_TRANSPORT_FRAME_BYTES;

mod driver;

const SEED: u64 = 7;
const CONN: u64 = 1;
const OTHER: u64 = 2;
const TYPE: u64 = 0xA;
const OTHER_TYPE: u64 = 0xB;

fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

fn conditions(latency: u64, jitter: u64, loss_percent: f32) -> LinkConditions {
    LinkConditions {
        latency: ms(latency),
        jitter: ms(jitter),
        loss_percent,
    }
}

fn link(latency: u64, jitter: u64, loss_percent: f32) -> SimulatedLink {
    SimulatedLink::new(conditions(latency, jitter, loss_percent), SEED)
}

/// A frame of `type_id` that holds `number`.
fn frame(type_id: u64, number: u32) -> Bytes {
    let mut bytes = vec![0, 0];
    bytes.extend_from_slice(&type_id.to_be_bytes());
    bytes.extend_from_slice(&4_u32.to_be_bytes());
    bytes.extend_from_slice(&number.to_be_bytes());
    bytes.into()
}

fn number(bytes: &Bytes) -> u32 {
    let (_, number) = bytes.split_last_chunk().expect("a frame that holds a number");
    u32::from_be_bytes(*number)
}

fn message(conn: u64, channel: ChannelKind, type_id: u64, number: u32) -> Message {
    Message {
        conn,
        channel,
        bytes: frame(type_id, number),
    }
}

fn received(message: Message) -> TransportEvent<u64> {
    let Message { conn, channel, bytes } = message;
    TransportEvent::Received { conn, channel, bytes }
}

fn ended(conn: u64, reason: DisconnectReason) -> TransportEvent<u64> {
    TransportEvent::Disconnected { conn, reason }
}

/// What the link gives the transport at `now`, as connection and number.
fn transmitted(link: &mut SimulatedLink, now: Instant) -> Vec<(u64, u32)> {
    let mut transmitted = Vec::new();
    let refused = link.transmit_due(now, |message| {
        transmitted.push((message.conn, number(&message.bytes)));
        Ok(())
    });
    assert!(refused.is_empty(), "{refused:?}");
    transmitted
}

#[derive(Debug, PartialEq)]
enum Heard {
    Connected(u64),
    Message(u64, u32),
    Ended(u64, DisconnectReason),
}

/// What the session hears of at `now`, when the transport reports `events`.
fn heard(link: &mut SimulatedLink, now: Instant, events: Vec<TransportEvent<u64>>) -> Vec<Heard> {
    link.receive(now, events)
        .into_iter()
        .map(|event| match event {
            TransportEvent::Connected { conn, .. } => Heard::Connected(conn),
            TransportEvent::Received { conn, bytes, .. } => Heard::Message(conn, number(&bytes)),
            TransportEvent::Disconnected { conn, reason } => Heard::Ended(conn, reason),
        })
        .collect()
}

/// The delays of `count` messages that set out together, in the order they
/// were sent, without the ones that are lost.
fn delays(link: &mut SimulatedLink, channel: ChannelKind, count: usize) -> Vec<Duration> {
    let now = Instant::now();
    (0..count)
        .filter_map(|_| link.arrival(now, channel))
        .map(|arrival| arrival - now)
        .collect()
}

#[test]
fn latency_delays_what_is_sent() {
    let start = Instant::now();
    let mut link = link(100, 0, 0.0);
    link.send(start, message(CONN, ReliableOrdered, TYPE, 1)).unwrap();
    link.send(start + ms(30), message(CONN, Unreliable, TYPE, 2)).unwrap();

    assert_eq!(transmitted(&mut link, start + ms(99)), []);
    assert_eq!(transmitted(&mut link, start + ms(100)), [(CONN, 1)]);
    assert_eq!(transmitted(&mut link, start + ms(129)), []);
    assert_eq!(transmitted(&mut link, start + ms(130)), [(CONN, 2)]);
    assert_eq!(transmitted(&mut link, start + ms(500)), []);
}

#[test]
fn latency_delays_what_is_received_but_not_a_new_connection() {
    let start = Instant::now();
    let mut link = link(100, 0, 0.0);
    let connected = TransportEvent::Connected {
        conn: CONN,
        addr: "127.0.0.1:1".parse().unwrap(),
    };
    let first = received(message(CONN, ReliableOrdered, TYPE, 1));

    assert_eq!(
        heard(&mut link, start, vec![connected, first]),
        [Heard::Connected(CONN)]
    );
    assert_eq!(heard(&mut link, start + ms(99), vec![]), []);
    assert_eq!(heard(&mut link, start + ms(100), vec![]), [Heard::Message(CONN, 1)]);
}

#[test]
fn a_received_message_keeps_its_connection_channel_and_bytes() {
    let start = Instant::now();
    let mut link = link(0, 0, 0.0);
    let events = link.receive(start, vec![received(message(OTHER, ReliableUnordered, TYPE, 3))]);
    let [TransportEvent::Received { conn, channel, bytes }] = events.as_slice() else {
        panic!("unexpected events {events:?}");
    };
    assert_eq!((*conn, *channel), (OTHER, ReliableUnordered));
    assert_eq!(*bytes, frame(TYPE, 3));
}

#[test]
fn jitter_spreads_the_delay_up_to_its_value_on_both_sides() {
    let delays = delays(&mut link(100, 30, 0.0), ReliableUnordered, 2_000);
    assert_eq!(delays.len(), 2_000);
    let (least, most) = (delays.iter().min().unwrap(), delays.iter().max().unwrap());
    assert!((ms(70)..ms(72)).contains(least), "{least:?}");
    assert!((ms(128)..=ms(130)).contains(most), "{most:?}");
}

#[test]
fn jitter_never_makes_a_delay_negative() {
    let delays = delays(&mut link(10, 30, 0.0), ReliableUnordered, 2_000);
    let at_once = delays.iter().filter(|delay| delay.is_zero()).count();
    assert!(
        (550..780).contains(&at_once),
        "a third of the delays is cut to 0: {at_once}"
    );
    let most = delays.iter().max().unwrap();
    assert!((ms(38)..=ms(40)).contains(most), "{most:?}");
}

#[test]
fn an_unreliable_message_is_lost_at_the_set_rate() {
    for (loss_percent, delivered) in [(0.0, 4_000..=4_000), (25.0, 2_880..=3_120), (99.0, 15..=70)] {
        let arrived = delays(&mut link(10, 0, loss_percent), Unreliable, 4_000);
        assert!(delivered.contains(&arrived.len()), "{loss_percent}: {}", arrived.len());
        assert!(arrived.iter().all(|delay| *delay == ms(10)));
    }
}

#[test]
fn a_lost_message_leaves_the_queue_in_both_directions() {
    let start = Instant::now();
    let mut link = link(0, 0, 50.0);
    for number in 0..1_000 {
        link.send(start, message(CONN, Unreliable, TYPE, number)).unwrap();
    }
    let sent = transmitted(&mut link, start).len();
    assert!((420..580).contains(&sent), "{sent}");

    let events = (0..1_000).map(|number| received(message(CONN, Unreliable, TYPE, number)));
    let heard = heard(&mut link, start, events.collect()).len();
    assert!((420..580).contains(&heard), "{heard}");
}

#[test]
fn a_reliable_message_arrives_one_round_trip_later_for_each_failed_attempt() {
    for channel in [ReliableOrdered, ReliableUnordered] {
        let delays = delays(&mut link(10, 0, 25.0), channel, 4_000);
        assert_eq!(delays.len(), 4_000, "a reliable message is never lost");
        let failed_at_least = |attempts: u32| {
            let least = ms(10) + ms(20) * attempts;
            delays.iter().filter(|delay| **delay >= least).count()
        };
        assert_eq!(failed_at_least(0), 4_000);
        assert!((880..1_120).contains(&failed_at_least(1)), "{}", failed_at_least(1));
        assert!((190..310).contains(&failed_at_least(2)), "{}", failed_at_least(2));
        assert!(delays.iter().all(|delay| (delay.as_millis() - 10) % 20 == 0));
    }
}

#[test]
fn loss_without_latency_does_not_delay_a_reliable_message() {
    for channel in [ReliableOrdered, ReliableUnordered] {
        let delays = delays(&mut link(0, 0, 50.0), channel, 1_000);
        assert_eq!(delays, vec![Duration::ZERO; 1_000]);
    }
}

#[test]
fn the_highest_loss_still_delivers_a_reliable_message() {
    let highest = 100.0_f32.next_down();
    let delays = delays(&mut link(10_000, 10_000, highest), ReliableOrdered, 100);
    assert_eq!(delays.len(), 100);
}

#[test]
fn the_ordered_channel_keeps_the_order_of_each_type_and_connection() {
    let start = Instant::now();
    let mut link = link(20, 20, 20.0);
    let lanes = [(CONN, TYPE), (CONN, OTHER_TYPE), (OTHER, TYPE)];
    let mut sent = 0;
    for step in 0..300 {
        for (conn, type_id) in lanes {
            let message = message(conn, ReliableOrdered, type_id, sent);
            link.send(start + ms(step), message).unwrap();
            sent += 1;
        }
    }

    let arrived: Vec<u32> = (0..5_000)
        .flat_map(|step| transmitted(&mut link, start + ms(step)))
        .map(|(_, number)| number)
        .collect();

    assert_eq!(arrived.len(), 900);
    for lane in 0..3 {
        let numbers = arrived.iter().filter(|number| **number % 3 == lane);
        assert!(
            numbers.is_sorted(),
            "a message overtook one of its own type and connection"
        );
    }
    for lanes in [[0, 1], [0, 2]] {
        let numbers = arrived.iter().filter(|number| lanes.contains(&(**number % 3)));
        assert!(!numbers.is_sorted(), "a type or a connection waited for another one");
    }
}

#[test]
fn the_other_channels_do_not_wait_for_a_late_message() {
    for channel in [ReliableUnordered, Unreliable] {
        let start = Instant::now();
        let mut link = link(100, 0, 0.0);
        link.send(start, message(CONN, channel, TYPE, 1)).unwrap();
        link.conditions = conditions(10, 0, 0.0);
        link.send(start, message(CONN, channel, TYPE, 2)).unwrap();
        assert_eq!(transmitted(&mut link, start + ms(10)), [(CONN, 2)]);
        assert_eq!(transmitted(&mut link, start + ms(100)), [(CONN, 1)]);
    }
}

#[test]
fn every_later_message_of_a_connection_waits_for_a_control_frame() {
    let start = Instant::now();
    let mut link = link(100, 0, 0.0);
    let control = Message {
        conn: CONN,
        channel: ReliableOrdered,
        bytes: codec::encode_assign_client_id(9),
    };
    link.send(start, control).unwrap();
    link.conditions = LinkConditions::default();
    for (number, channel) in [(1, Unreliable), (2, ReliableUnordered), (3, ReliableOrdered)] {
        link.send(start, message(CONN, channel, TYPE, number)).unwrap();
    }
    link.send(start, message(OTHER, ReliableOrdered, TYPE, 4)).unwrap();

    assert_eq!(transmitted(&mut link, start + ms(99)), [(OTHER, 4)]);
    assert_eq!(
        transmitted(&mut link, start + ms(100)),
        [(CONN, 9), (CONN, 1), (CONN, 2), (CONN, 3)]
    );
}

#[test]
fn changed_conditions_apply_to_what_is_queued_after_them() {
    let start = Instant::now();
    let mut link = link(100, 0, 0.0);
    link.send(start, message(CONN, ReliableOrdered, TYPE, 1)).unwrap();
    link.conditions = conditions(10, 0, 0.0);
    link.send(start, message(CONN, ReliableOrdered, OTHER_TYPE, 2)).unwrap();
    link.send(start, message(CONN, ReliableOrdered, TYPE, 3)).unwrap();

    assert_eq!(transmitted(&mut link, start + ms(10)), [(CONN, 2)]);
    assert_eq!(transmitted(&mut link, start + ms(99)), []);
    assert_eq!(transmitted(&mut link, start + ms(100)), [(CONN, 1), (CONN, 3)]);
}

#[test]
fn the_end_of_a_connection_follows_the_messages_received_before_it() {
    let start = Instant::now();
    let mut link = link(50, 0, 0.0);
    link.send(start, message(CONN, ReliableOrdered, TYPE, 1)).unwrap();
    link.send(start, message(OTHER, ReliableOrdered, TYPE, 2)).unwrap();
    let first = received(message(CONN, ReliableOrdered, TYPE, 3));
    assert_eq!(heard(&mut link, start, vec![first]), []);
    let batch = vec![
        received(message(CONN, Unreliable, TYPE, 4)),
        ended(CONN, DisconnectReason::RemoteClose),
        received(message(OTHER, ReliableOrdered, TYPE, 5)),
    ];
    assert_eq!(heard(&mut link, start + ms(20), batch), []);
    link.send(start + ms(20), message(CONN, ReliableOrdered, TYPE, 6))
        .expect("the session has not heard of the end");

    assert_eq!(transmitted(&mut link, start + ms(300)), [(OTHER, 2)]);
    assert_eq!(heard(&mut link, start + ms(50), vec![]), [Heard::Message(CONN, 3)]);
    assert_eq!(
        heard(&mut link, start + ms(70), vec![]),
        [
            Heard::Message(CONN, 4),
            Heard::Message(OTHER, 5),
            Heard::Ended(CONN, DisconnectReason::RemoteClose),
        ]
    );
    assert_eq!(heard(&mut link, start + ms(300), vec![]), [], "one end is heard once");
}

#[test]
fn the_end_of_a_connection_with_nothing_waiting_is_heard_at_once() {
    let mut link = link(50, 0, 0.0);
    let lost = DisconnectReason::Lost("timed out".into());
    assert_eq!(
        heard(&mut link, Instant::now(), vec![ended(CONN, lost.clone())]),
        [Heard::Ended(CONN, lost)]
    );
}

#[test]
fn a_connection_this_side_ended_drops_what_was_received() {
    let start = Instant::now();
    let mut link = link(50, 0, 0.0);
    let batch = vec![
        received(message(CONN, ReliableOrdered, TYPE, 1)),
        received(message(OTHER, ReliableOrdered, TYPE, 2)),
        ended(CONN, DisconnectReason::LocalClose),
    ];
    assert_eq!(
        heard(&mut link, start, batch),
        [Heard::Ended(CONN, DisconnectReason::LocalClose)]
    );
    assert_eq!(heard(&mut link, start + ms(50), vec![]), [Heard::Message(OTHER, 2)]);
}

#[test]
fn dropping_a_connection_leaves_the_others_and_hastens_its_end() {
    let start = Instant::now();
    let mut link = link(50, 0, 0.0);
    for (conn, number) in [(CONN, 1), (OTHER, 2)] {
        link.send(start, message(conn, ReliableOrdered, TYPE, number)).unwrap();
    }
    let batch = vec![
        received(message(CONN, ReliableOrdered, TYPE, 3)),
        received(message(OTHER, ReliableOrdered, TYPE, 4)),
        ended(CONN, DisconnectReason::RemoteClose),
    ];
    assert_eq!(heard(&mut link, start, batch), []);

    link.drop_connection(CONN);

    assert_eq!(
        heard(&mut link, start, vec![]),
        [Heard::Ended(CONN, DisconnectReason::RemoteClose)]
    );
    assert_eq!(transmitted(&mut link, start + ms(50)), [(OTHER, 2)]);
    assert_eq!(heard(&mut link, start + ms(50), vec![]), [Heard::Message(OTHER, 4)]);
    assert_eq!((link.outbound.bytes, link.inbound.bytes), (0, 0));
}

#[test]
fn a_dropped_connection_gives_its_room_back() {
    let start = Instant::now();
    let mut link = link(50, 0, 0.0);
    link.send(start, message(CONN, ReliableOrdered, TYPE, 1)).unwrap();
    link.send(start, message(OTHER, ReliableOrdered, TYPE, 2)).unwrap();
    let both = link.outbound.bytes;

    link.drop_connection(CONN);

    assert_eq!(link.outbound.bytes * 2, both);
    assert!(link.outbound.bytes > frame(TYPE, 2).len());
    assert_eq!(link.outbound.sequences.len(), 1);
}

/// A message that fills `bytes` of a direction, with what it takes to wait.
fn filling(bytes: usize) -> Message {
    Message {
        conn: CONN,
        channel: ReliableOrdered,
        bytes: vec![0; bytes - WAITING_OVERHEAD_BYTES].into(),
    }
}

/// The largest frame a transport takes, which holds `number`.
fn largest(number: u32) -> Message {
    let mut bytes = frame(TYPE, number).to_vec();
    bytes.resize(MAX_TRANSPORT_FRAME_BYTES - 4, 0);
    bytes.extend_from_slice(&number.to_be_bytes());
    Message {
        conn: CONN,
        channel: ReliableOrdered,
        bytes: bytes.into(),
    }
}

#[test]
fn a_full_direction_refuses_what_is_sent_until_a_message_goes_on() {
    let start = Instant::now();
    let mut link = link(100, 0, 0.0);
    let refused = link.send(start, filling(LINK_QUEUE_BYTE_CAPACITY + 1));
    assert!(matches!(refused, Err(TransportError::Backpressure)));

    link.send(start, filling(LINK_QUEUE_BYTE_CAPACITY))
        .expect("a message that fits exactly");
    let refused = link.send(start, message(OTHER, Unreliable, TYPE, 1));
    assert!(matches!(refused, Err(TransportError::Backpressure)));

    assert_eq!(transmitted(&mut link, start + ms(99)), []);
    assert_eq!(transmitted(&mut link, start + ms(100)).len(), 1);
    link.send(start, message(OTHER, Unreliable, TYPE, 1))
        .expect("the direction is empty again");
}

#[test]
fn a_full_direction_passes_on_what_was_received_first_before_it_is_due() {
    let start = Instant::now();
    let mut link = link(100, 0, 0.0);
    let exact = received(filling(LINK_QUEUE_BYTE_CAPACITY));
    assert_eq!(heard(&mut link, start, vec![exact]), []);
    let next = received(message(CONN, ReliableOrdered, TYPE, 1));
    assert_eq!(heard(&mut link, start, vec![next]), [Heard::Message(CONN, 0)]);
    assert_eq!(heard(&mut link, start + ms(99), vec![]), []);
    assert_eq!(heard(&mut link, start + ms(100), vec![]), [Heard::Message(CONN, 1)]);
}

#[test]
fn a_direction_that_overflows_keeps_the_order_of_the_largest_frames() {
    let start = Instant::now();
    let mut link = link(100, 0, 0.0);
    let fit = LINK_QUEUE_BYTE_CAPACITY / (MAX_TRANSPORT_FRAME_BYTES + WAITING_OVERHEAD_BYTES);
    assert!(fit >= 2, "a direction holds more than one of the largest frames");
    let fit = u32::try_from(fit).unwrap();
    let batch = (0..fit + 2).map(|number| received(largest(number)));

    let early = [Heard::Message(CONN, 0), Heard::Message(CONN, 1)];
    assert_eq!(heard(&mut link, start, batch.collect()), early);
    let rest: Vec<Heard> = (2..fit + 2).map(|number| Heard::Message(CONN, number)).collect();
    assert_eq!(heard(&mut link, start + ms(100), vec![]), rest);
}

#[test]
fn a_reliable_message_waits_for_room_in_the_transport_with_what_follows_it() {
    let start = Instant::now();
    let mut link = link(10, 0, 0.0);
    for (conn, channel, number) in [
        (CONN, ReliableOrdered, 1),
        (CONN, ReliableUnordered, 2),
        (CONN, Unreliable, 3),
        (OTHER, ReliableOrdered, 4),
    ] {
        link.send(start, message(conn, channel, TYPE, number)).unwrap();
    }
    let waiting = link.outbound.bytes;

    let mut offered = Vec::new();
    let refused = link.transmit_due(start + ms(10), |message| {
        offered.push(number(&message.bytes));
        if message.conn == CONN {
            Err(TransportError::Backpressure)
        } else {
            Ok(())
        }
    });

    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(offered, [1, 4]);
    assert_eq!(link.outbound.bytes, waiting / 4 * 3);
    link.send(start + ms(5), message(CONN, ReliableOrdered, TYPE, 5))
        .unwrap();
    assert_eq!(
        transmitted(&mut link, start + ms(15)),
        [(CONN, 1), (CONN, 2), (CONN, 3), (CONN, 5)]
    );
}

#[test]
fn a_message_the_transport_refuses_for_good_is_returned_with_its_connection() {
    let start = Instant::now();
    let mut link = link(10, 0, 0.0);
    link.send(start, message(CONN, Unreliable, TYPE, 1)).unwrap();
    link.send(start, message(OTHER, ReliableOrdered, TYPE, 2)).unwrap();

    let refused = link.transmit_due(start + ms(10), |message| {
        Err(if message.conn == CONN {
            TransportError::Backpressure
        } else {
            TransportError::Closed
        })
    });

    assert!(
        matches!(
            refused.as_slice(),
            [(CONN, TransportError::Backpressure), (OTHER, TransportError::Closed)]
        ),
        "{refused:?}"
    );
    assert_eq!(transmitted(&mut link, start + ms(500)), []);
}

#[test]
fn a_sequence_is_forgotten_once_its_last_message_is_due() {
    let start = Instant::now();
    let mut link = link(10, 0, 0.0);
    link.send(start, message(CONN, ReliableOrdered, TYPE, 1)).unwrap();
    heard(
        &mut link,
        start,
        vec![received(message(CONN, ReliableOrdered, TYPE, 2))],
    );
    transmitted(&mut link, start + ms(9));
    heard(&mut link, start + ms(9), vec![]);
    assert_eq!((link.outbound.sequences.len(), link.inbound.sequences.len()), (1, 1));

    transmitted(&mut link, start + ms(10));
    heard(&mut link, start + ms(10), vec![]);
    assert_eq!((link.outbound.sequences.len(), link.inbound.sequences.len()), (0, 0));
}

#[test]
fn a_link_is_done_once_it_has_no_condition_and_nothing_waits() {
    let start = Instant::now();
    let mut link = link(10, 0, 0.0);
    assert!(!link.is_done(), "a condition is set");
    link.send(start, message(CONN, ReliableOrdered, TYPE, 1)).unwrap();
    link.conditions = LinkConditions::default();
    assert!(!link.is_done(), "a sent message waits");
    transmitted(&mut link, start + ms(10));
    assert!(link.is_done());

    link.conditions = conditions(10, 0, 0.0);
    let late = received(message(CONN, ReliableOrdered, TYPE, 2));
    heard(&mut link, start, vec![late]);
    link.conditions = LinkConditions::default();
    assert!(!link.is_done(), "a received message waits");
    heard(&mut link, start + ms(10), vec![]);
    assert!(link.is_done());
}
