//! The link conditions that an inspection command sets in a running session.

use super::Numbered;
use super::support::*;
use acacia_net::NetMessage;
use acacia_net::SessionRole;
use acacia_net::engine::NetSessionEngine as _;
use acacia_net::engine::session_status;

const SERVER: u16 = 1;
const CLIENT: u16 = 2;

/// The longest latency, in milliseconds. No test waits this long, so what
/// arrives was not held back by it.
const NEVER: u32 = 10_000;

/// The largest loss below 100. One in ten million messages gets through.
const NEARLY_ALL: f32 = 99.999_99;

/// A message that no transport sends again.
#[derive(NetMessage, Debug, Clone)]
struct Lossy {
    n: u32,
}

/// An app that runs on this thread and speaks `Numbered` and `Lossy`.
struct Peer {
    numbered: (App, Sender<Numbered>),
    lossy: Sender<Lossy>,
}

impl Peer {
    fn new(fabric: &LoopbackFabric, port: u16, launch: &[(&str, &str)]) -> Self {
        let plugin = NetPlugin::new()
            .transport(TransportChoice::Loopback {
                fabric: fabric.clone(),
                local: addr(port),
            })
            .same_thread();
        let lossy = plugin.bidir::<Lossy>(ChannelKind::Unreliable);
        Self {
            numbered: peer(plugin, launch_values(launch)),
            lossy: lossy.get(),
        }
    }

    fn session<T>(&self, use_it: impl FnOnce(&NetSession) -> T) -> T {
        use_it(&self.numbered.0.world.resource::<NetSession>())
    }

    fn update(&mut self) {
        self.numbered.0.update();
    }

    fn stop(&mut self) {
        self.session(NetSession::stop).expect("the session stops");
        self.update();
    }

    fn numbers(&self) -> Vec<u32> {
        let inbox = self.numbered.0.world.resource::<NetInbox<Numbered>>();
        inbox.drain().into_iter().map(|(_, _, message)| message.n).collect()
    }

    fn lossy_numbers(&self) -> Vec<u32> {
        let inbox = self.numbered.0.world.resource::<NetInbox<Lossy>>();
        inbox.drain().into_iter().map(|(_, _, message)| message.n).collect()
    }
}

/// A server on `launch` and a client that is connected to it, which knows the
/// server as the returned connection.
fn session(launch: &[(&str, &str)]) -> (Peer, Peer, ConnectionId) {
    let fabric = LoopbackFabric::new();
    let mut server = Peer::new(&fabric, SERVER, launch);
    let mut client = Peer::new(&fabric, CLIENT, &[]);
    let conn = start(&mut server, &mut client);
    (server, client, conn)
}

fn start(server: &mut Peer, client: &mut Peer) -> ConnectionId {
    server
        .session(|session| session.start_authority_at(SessionRole::Server, addr(SERVER), None))
        .expect("the server starts");
    server.update();
    let conn = client
        .session(|session| session.start_client_at(addr(SERVER), None))
        .expect("the client dials");
    drive(&mut server.numbered.0, &mut client.numbered.0, |_, client| {
        let state = session_status(&client.world.resource::<NetSession>()).state;
        (state == SessionState::Running).then_some(())
    });
    conn
}

fn simulate(peer: &mut Peer, latency_ms: u32, loss_percent: f32) {
    let record = set_link_conditions(&mut peer.numbered.0, Some(latency_ms), None, Some(loss_percent));
    assert_eq!(record.link_conditions.latency_ms, latency_ms);
    assert_eq!(record.link_conditions.loss_percent, loss_percent);
}

#[test]
fn a_command_to_either_side_delays_a_round_trip_twice() {
    let (mut server, mut client, conn) = session(&[]);
    simulate(&mut server, 40, 0.0);
    let took = round_trip(&mut server.numbered, &mut client.numbered, conn);
    assert!(took >= Duration::from_millis(80), "{took:?}");

    simulate(&mut client, 30, 0.0);
    let took = round_trip(&mut server.numbered, &mut client.numbered, conn);
    assert!(took >= Duration::from_millis(140), "{took:?}");
}

#[test]
fn a_command_loses_messages_until_the_loss_is_zero_again() {
    let (mut server, mut client, conn) = session(&[]);
    let send = |client: &mut Peer, server: &mut Peer, n: u32| {
        client.lossy.send(conn, Lossy { n }).expect("the client sends");
        client.update();
        server.update();
        server.lossy_numbers()
    };
    assert_eq!(send(&mut client, &mut server, 1), [1]);

    simulate(&mut server, 0, NEARLY_ALL);
    assert_eq!(send(&mut client, &mut server, 2), Vec::<u32>::new());

    simulate(&mut server, 0, 0.0);
    assert_eq!(send(&mut client, &mut server, 3), [3]);
}

#[test]
fn messages_that_wait_when_the_link_is_left_alone_again_still_arrive_in_order() {
    let (mut server, mut client, conn) = session(&[]);
    simulate(&mut server, 100, 0.0);
    let sent = Instant::now();
    for n in 1..=3 {
        client.numbered.1.send(conn, Numbered { n }).expect("the client sends");
    }
    client.update();
    server.update();

    simulate(&mut server, 0, 0.0);
    client
        .numbered
        .1
        .send(conn, Numbered { n: 4 })
        .expect("the client sends");
    client.update();

    let mut numbers = Vec::new();
    wait_for(|| {
        server.update();
        numbers.extend(server.numbers());
        (numbers.len() >= 4).then_some(())
    });
    assert_eq!(numbers, [1, 2, 3, 4]);
    assert!(sent.elapsed() >= Duration::from_millis(100));
}

#[test]
fn a_link_that_is_left_alone_again_delays_nothing() {
    let (mut server, mut client, conn) = session(&[]);
    simulate(&mut server, NEVER, 0.0);
    server.update();
    simulate(&mut server, 0, 0.0);
    round_trip(&mut server.numbered, &mut client.numbered, conn);
}

#[test]
fn a_restarted_session_simulates_its_launch_values_again() {
    let (mut server, mut client, _) = session(&[("net.sim.latency", "40")]);
    simulate(&mut server, NEVER, 0.0);
    server.update();
    client.stop();
    server.stop();

    let conn = start(&mut server, &mut client);

    let took = round_trip(&mut server.numbered, &mut client.numbered, conn);
    assert!(took >= Duration::from_millis(80), "{took:?}");
    assert_eq!(inspect(&server.numbered.0).link_conditions.latency_ms, 40);
}
