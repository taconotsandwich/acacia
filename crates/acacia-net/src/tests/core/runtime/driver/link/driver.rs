//! Two drivers over loopback, on a clock the test controls.

use super::*;
use crate::NetMessage;
use crate::core::message::NetInbox;
use crate::core::net::{ConnectionId, NetEvent, SessionRole, SessionState};
use crate::core::runtime::{NetCommand, NetRuntimeHandle, create_shared};
use crate::core::sender::Sender;
use crate::core::transport::loopback::LoopbackFabric;
use crate::core::transport::{EndpointFactory, TransportChoice};

#[derive(NetMessage, Debug, Clone)]
struct Numbered {
    n: u32,
}

const SERVER: &str = "127.0.0.1:1";
const CLIENT: &str = "127.0.0.1:2";

/// No message arrived.
const NOTHING: [u32; 0] = [];

struct Peer {
    driver: NetDriver,
    handle: NetRuntimeHandle,
    inbox: NetInbox<Numbered>,
}

impl Peer {
    fn new(fabric: &LoopbackFabric, address: &str) -> Self {
        let endpoint = TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: address.parse().unwrap(),
        };
        let (shared, cmd_rx) = create_shared();
        let handle = NetRuntimeHandle { inner: shared.clone() };
        let inbox = NetInbox::new();
        handle.attach_inbox::<Numbered>(inbox.handle());
        Self {
            driver: NetDriver::new(EndpointFactory::new(Some(endpoint), None), cmd_rx, shared),
            handle,
            inbox,
        }
    }

    fn start(&self, role: SessionRole) -> Option<ConnectionId> {
        self.handle
            .start_with_transport(role, SERVER.parse().unwrap(), None)
            .expect("the start is queued")
    }

    fn simulate(&self, conditions: LinkConditions) {
        self.command(NetCommand::SetLinkConditions(conditions));
    }

    fn command(&self, command: NetCommand) {
        self.handle.send(command).expect("the command is queued");
    }

    fn send(&self, conn: ConnectionId, channel: ChannelKind, n: u32) {
        Sender::new(self.handle.clone(), channel)
            .send(conn, Numbered { n })
            .expect("the message is queued");
    }

    fn pump(&mut self, now: Instant) {
        assert!(self.driver.pump_at(now));
    }

    /// Pump at `now`, and return the numbers that arrived.
    fn received(&mut self, now: Instant) -> Vec<u32> {
        self.pump(now);
        self.inbox
            .drain()
            .into_iter()
            .map(|(_, _, message)| message.n)
            .collect()
    }

    /// The new connections among the events since the last call.
    fn connections(&self) -> Vec<ConnectionId> {
        self.handle
            .drain_events()
            .into_iter()
            .map(|event| match event {
                NetEvent::Connected { conn, .. } => conn,
                other => panic!("unexpected event {other:?}"),
            })
            .collect()
    }

    /// The connection that ended and why, when that is the only event since
    /// the last call.
    fn ended(&self) -> Option<(ConnectionId, DisconnectReason)> {
        match self.handle.drain_events().as_slice() {
            [] => None,
            [NetEvent::Disconnected { conn, reason }] => Some((*conn, reason.clone())),
            other => panic!("unexpected events {other:?}"),
        }
    }

    fn state(&self) -> SessionState {
        self.handle.status().state
    }
}

struct Session {
    server: Peer,
    client: Peer,
    /// The client, as the server names it.
    client_conn: ConnectionId,
    /// The server, as the client names it.
    server_conn: ConnectionId,
}

/// A server and a client that connected at `now` over a link that changes
/// nothing.
fn session(now: Instant) -> Session {
    let fabric = LoopbackFabric::new();
    let mut server = Peer::new(&fabric, SERVER);
    let mut client = Peer::new(&fabric, CLIENT);
    server.start(SessionRole::Server);
    server.pump(now);
    let server_conn = client.start(SessionRole::Client).expect("a client dials");
    client.pump(now);
    server.pump(now);
    client.pump(now);
    let [client_conn] = server.connections()[..] else {
        panic!("the server has one client");
    };
    assert_eq!(client.connections(), [server_conn]);
    Session {
        server,
        client,
        client_conn,
        server_conn,
    }
}

#[test]
fn one_side_delays_what_it_sends_and_what_it_receives() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(100, 0, 0.0));

    session.client.send(session.server_conn, ReliableOrdered, 1);
    session.client.pump(start);
    assert_eq!(session.server.received(start), NOTHING);
    assert_eq!(session.server.received(start + ms(99)), NOTHING);
    assert_eq!(session.server.received(start + ms(100)), [1]);

    session.server.send(session.client_conn, ReliableOrdered, 2);
    session.server.pump(start + ms(100));
    assert_eq!(session.server.handle.stats().frames_sent, 1);
    session.server.pump(start + ms(199));
    assert_eq!(session.client.received(start + ms(199)), NOTHING);
    session.server.pump(start + ms(200));
    assert_eq!(session.client.received(start + ms(200)), [2]);
}

#[test]
fn a_broadcast_is_delayed_too() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(100, 0, 0.0));
    Sender::new(session.server.handle.clone(), Unreliable)
        .broadcast(Numbered { n: 1 })
        .unwrap();

    session.server.pump(start);
    session.server.pump(start + ms(99));
    assert_eq!(session.client.received(start + ms(99)), NOTHING);
    session.server.pump(start + ms(100));
    assert_eq!(session.client.received(start + ms(100)), [1]);
}

#[test]
fn a_client_connects_once_its_delayed_identity_arrives() {
    let start = Instant::now();
    let fabric = LoopbackFabric::new();
    let mut server = Peer::new(&fabric, SERVER);
    let mut client = Peer::new(&fabric, CLIENT);
    server.start(SessionRole::Host);
    server.simulate(conditions(100, 0, 0.0));
    server.pump(start);
    let server_conn = client.start(SessionRole::Client).expect("a client dials");
    client.simulate(conditions(30, 0, 0.0));
    client.pump(start);
    server.pump(start);
    let [client_conn] = server.connections()[..] else {
        panic!("the server has one client");
    };
    server.simulate(LinkConditions::default());
    server.send(client_conn, Unreliable, 1);

    server.pump(start + ms(99));
    assert_eq!(client.received(start + ms(99)), NOTHING);
    server.pump(start + ms(100));
    assert_eq!(client.received(start + ms(100)), NOTHING);
    assert_eq!(client.received(start + ms(129)), NOTHING);
    assert_eq!(client.connections(), []);
    assert_eq!(client.received(start + ms(130)), [1]);
    assert_eq!(client.connections(), [server_conn]);
    assert_eq!(client.state(), SessionState::Running);
}

/// One way a connection ends, with its name.
type End = (&'static str, fn(&mut Session));

#[test]
fn a_connection_is_on_record_until_it_ends() {
    let ends: [End; 6] = [
        ("the server disconnects it", |session| {
            session.server.command(NetCommand::Disconnect(session.client_conn));
        }),
        ("the server cancels it", |session| {
            session.server.command(NetCommand::CancelConnect(session.client_conn));
        }),
        ("the client leaves", |session| session.client.handle.stop().unwrap()),
        ("the client breaks the protocol", |session| {
            let conn = session.client_conn;
            session
                .server
                .driver
                .disconnect_protocol_violation(conn, "broken".into());
        }),
        ("the server stops", |session| session.server.handle.stop().unwrap()),
        ("a start of the server fails", |session| {
            let generation = session.server.handle.status().generation;
            session
                .server
                .driver
                .fail_start(generation, None, "refused".into(), None);
        }),
    ];
    for (name, end) in ends {
        let now = Instant::now();
        let mut session = session(now);
        let client = session.server.handle.connection_record(session.client_conn);
        let server = session.client.handle.connection_record(session.server_conn);
        for (record, address) in [(client, CLIENT), (server, SERVER)] {
            let record = record.expect("the connection is open");
            assert_eq!(record.address, address.parse().unwrap());
            assert_eq!(record.transport, None);
            assert!(record.client_data.is_none());
        }

        end(&mut session);
        session.client.pump(now);
        session.server.pump(now);
        session.client.pump(now);

        let client = session.server.handle.connection_record(session.client_conn);
        assert!(client.is_none(), "{name}: the server still has it");
        let server = session.client.handle.connection_record(session.server_conn);
        assert!(server.is_none(), "{name}: the client still has it");
    }
}

#[test]
fn a_connection_that_is_not_open_yet_is_not_on_record() {
    let now = Instant::now();
    let fabric = LoopbackFabric::new();
    let mut server = Peer::new(&fabric, SERVER);
    let mut client = Peer::new(&fabric, CLIENT);
    server.start(SessionRole::Server);
    server.pump(now);
    let server_conn = client.start(SessionRole::Client).expect("a client dials");
    assert!(client.handle.connection_record(server_conn).is_none());

    client.command(NetCommand::CancelConnect(server_conn));
    client.pump(now);
    server.pump(now);
    client.pump(now);

    assert!(client.handle.connection_record(server_conn).is_none());
}

#[test]
fn a_disconnect_is_reported_after_the_messages_received_before_it() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(50, 0, 0.0));
    session.client.send(session.server_conn, ReliableOrdered, 1);
    session.client.send(session.server_conn, ReliableOrdered, 2);
    session.client.pump(start);
    session.client.command(NetCommand::Disconnect(session.server_conn));
    session.client.pump(start);

    assert_eq!(session.server.received(start), NOTHING);
    assert_eq!(session.server.received(start + ms(49)), NOTHING);
    assert_eq!(session.server.ended(), None);
    assert_eq!(session.server.received(start + ms(50)), [1, 2]);
    assert_eq!(
        session.server.ended(),
        Some((session.client_conn, DisconnectReason::RemoteClose))
    );
}

#[test]
fn disconnecting_a_peer_drops_what_waits_for_it_at_once() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(50, 0, 0.0));
    session.client.send(session.server_conn, ReliableOrdered, 1);
    session.client.pump(start);
    session.server.send(session.client_conn, ReliableOrdered, 2);
    assert_eq!(session.server.received(start), NOTHING);

    session.server.command(NetCommand::Disconnect(session.client_conn));
    session.server.pump(start);

    assert_eq!(
        session.server.ended(),
        Some((session.client_conn, DisconnectReason::LocalClose))
    );
    assert_eq!(session.server.received(start + ms(50)), NOTHING);
    assert_eq!(session.client.received(start + ms(50)), NOTHING);
}

#[test]
fn stopping_drops_what_waits_and_the_conditions() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(50, 0, 0.0));
    session.client.send(session.server_conn, ReliableOrdered, 1);
    session.client.pump(start);
    session.server.send(session.client_conn, ReliableOrdered, 2);
    assert_eq!(session.server.received(start), NOTHING);

    session.server.handle.stop().unwrap();
    session.server.pump(start);

    assert_eq!(session.server.state(), SessionState::Stopped);
    assert!(session.server.driver.link.is_none());
    assert_eq!(
        session.server.ended(),
        Some((session.client_conn, DisconnectReason::LocalClose))
    );
    session.server.start(SessionRole::Server);
    assert_eq!(session.server.received(start + ms(50)), NOTHING);
    assert_eq!(session.client.received(start + ms(50)), NOTHING);
}

#[test]
fn a_client_whose_server_left_drops_the_conditions() {
    let start = Instant::now();
    let mut session = session(start);
    session.client.simulate(conditions(50, 0, 0.0));
    session.client.pump(start);
    session.server.handle.stop().unwrap();
    session.server.pump(start);

    session.client.pump(start);

    assert_eq!(session.client.state(), SessionState::Stopped);
    assert!(session.client.driver.link.is_none());
}

#[test]
fn conditions_can_change_while_messages_wait() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(100, 0, 0.0));
    session.server.send(session.client_conn, ReliableOrdered, 1);
    session.server.simulate(conditions(10, 0, 0.0));
    session.server.send(session.client_conn, ReliableUnordered, 2);
    session.server.simulate(LinkConditions::default());
    session.server.send(session.client_conn, ReliableOrdered, 3);
    session.server.pump(start);
    assert!(session.server.driver.link.is_some(), "messages wait");

    session.server.pump(start + ms(10));
    assert_eq!(session.client.received(start + ms(10)), [2]);
    session.server.pump(start + ms(100));
    assert_eq!(session.client.received(start + ms(100)), [1, 3]);

    assert!(session.server.driver.link.is_none(), "nothing is simulated");
    session.server.send(session.client_conn, ReliableOrdered, 4);
    session.server.pump(start + ms(100));
    assert_eq!(session.client.received(start + ms(100)), [4]);
}

#[test]
fn a_link_exists_only_while_an_active_session_simulates_something() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(LinkConditions::default());
    session.server.pump(start);
    assert!(session.server.driver.link.is_none());

    let mut stopped = Peer::new(&LoopbackFabric::new(), CLIENT);
    stopped.simulate(conditions(50, 0, 0.0));
    stopped.pump(start);
    assert!(stopped.driver.link.is_none());
    stopped.start(SessionRole::Client);
    stopped.simulate(conditions(50, 0, 0.0));
    stopped.pump(start);
    assert_eq!(stopped.state(), SessionState::Stopped, "no server listens");
    assert!(stopped.driver.link.is_none());
}

#[test]
fn a_start_that_fails_drops_the_conditions() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(50, 0, 0.0));
    session.server.pump(start);
    let generation = session.server.handle.status().generation;
    session
        .server
        .driver
        .fail_start(generation, None, "refused".into(), None);
    assert!(session.server.driver.link.is_none());
}

#[test]
fn each_link_draws_its_own_random_numbers() {
    let start = Instant::now();
    let mut session = session(start);
    let seeds = [&mut session.server, &mut session.client].map(|peer| {
        peer.simulate(conditions(0, 10, 0.0));
        peer.pump(start);
        peer.driver.link.as_ref().expect("a link").seed
    });
    assert_ne!(seeds[0], seeds[1]);
}

#[test]
fn a_message_that_finds_no_room_is_refused_as_an_error_of_its_connection() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(50, 0, 0.0));
    session.server.pump(start);
    let link = session.server.driver.link.as_mut().expect("a link");
    link.outbound.bytes = LINK_QUEUE_BYTE_CAPACITY;

    session.server.send(session.client_conn, ReliableOrdered, 1);
    session.server.pump(start);

    let events = session.server.handle.drain_events();
    let [NetEvent::Error { conn, error }] = events.as_slice() else {
        panic!("unexpected events {events:?}");
    };
    assert_eq!(*conn, Some(session.client_conn));
    assert_eq!(*error, TransportError::Backpressure.to_string());
    let stats = session.server.handle.stats();
    assert_eq!((stats.frames_sent, stats.transport_errors), (0, 1));
}

#[test]
fn a_delayed_message_the_transport_refuses_is_an_error_of_its_connection() {
    let start = Instant::now();
    let mut session = session(start);
    session.server.simulate(conditions(50, 0, 0.0));
    session.server.send(session.client_conn, ReliableOrdered, 1);
    session.server.pump(start);
    assert_eq!(session.server.ended(), None);
    drop(session.client);

    session.server.pump(start + ms(50));

    let events = session.server.handle.drain_events();
    let [NetEvent::Error { conn, .. }, NetEvent::Disconnected { .. }] = events.as_slice() else {
        panic!("unexpected events {events:?}");
    };
    assert_eq!(*conn, Some(session.client_conn));
}

#[test]
fn the_command_takes_no_room_among_the_queued_bytes() {
    let command = NetCommand::SetLinkConditions(conditions(50, 0, 0.0));
    assert_eq!(command.queued_bytes(), 0);
    let text = format!("{command:?}");
    assert!(
        text.starts_with("SetLinkConditions(") && text.contains("50ms"),
        "{text}"
    );
}
