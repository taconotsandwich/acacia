//! The link conditions a session simulates because its launch values say so.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, OnceLock};

use super::Numbered;
use super::support::*;
use acacia_ecs::Phase;
use acacia_events::{EngineEventQueue, EventBlock, EventId};

const SERVER: u16 = 1;
const CLIENT: u16 = 2;

/// What the log says once for each start that simulates something.
const SIMULATES: &str = "the network session simulates link conditions";

fn plugin(fabric: &LoopbackFabric, port: u16) -> NetPlugin {
    NetPlugin::new().transport(TransportChoice::Loopback {
        fabric: fabric.clone(),
        local: addr(port),
    })
}

/// Two peers that run on this thread, with their launch values.
fn peers(server: LaunchValues, client: LaunchValues) -> [(App, Sender<Numbered>); 2] {
    let fabric = LoopbackFabric::new();
    [
        peer(plugin(&fabric, SERVER).same_thread(), server),
        peer(plugin(&fabric, CLIENT).same_thread(), client),
    ]
}

fn latency(milliseconds: &str) -> LaunchValues {
    launch_values(&[("net.sim.latency", milliseconds)])
}

fn start_server(app: &App) {
    app.world
        .resource::<NetSession>()
        .start_server(addr(SERVER))
        .expect("the server starts");
}

fn connect(app: &App) -> ConnectionId {
    app.world
        .resource::<NetSession>()
        .connect(addr(SERVER))
        .expect("the client dials")
}

fn stop(app: &mut App) {
    app.world.resource::<NetSession>().stop().expect("the session stops");
    app.update();
}

#[derive(Clone, Default)]
struct LogOutput(Arc<Mutex<Vec<u8>>>);

impl Write for LogOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A subscriber that takes nothing and outlives every capture of this binary.
///
/// `tracing` decides once whether a log line is on, when a thread first
/// reaches it. While one subscriber exists it asks only that thread's own, so
/// a test on a thread that captures nothing turns the line off for the thread
/// that does. Beside a second subscriber it asks every one, and each thread's
/// own decides at each event. It is no thread's default and no global one, so
/// no event reaches it.
static IDLE_SUBSCRIBER: OnceLock<tracing::Dispatch> = OnceLock::new();

/// What this thread logs during `action`.
fn log_of(action: impl FnOnce()) -> String {
    IDLE_SUBSCRIBER.get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
    let output = LogOutput::default();
    let writer = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, action);
    let bytes = output.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn one_simulated_side_adds_its_latency_twice_to_the_round_trip() {
    for (server_values, client_values, least) in [
        (latency("40"), LaunchValues::default(), 80),
        (LaunchValues::default(), latency("40"), 80),
        (latency("40"), latency("30"), 140),
    ] {
        let [mut server, mut client] = peers(server_values, client_values);
        start_server(&server.0);
        server.0.update();
        let conn = connect(&client.0);
        let took = round_trip(&mut server, &mut client, conn);
        assert!(took >= Duration::from_millis(least), "{took:?} is below {least} ms");
    }
}

#[test]
fn a_host_simulates_its_conditions() {
    let [mut host, mut client] = peers(latency("40"), LaunchValues::default());
    host.0
        .world
        .resource::<NetSession>()
        .start_host(addr(SERVER))
        .expect("the host starts");
    host.0.update();
    let conn = connect(&client.0);
    let took = round_trip(&mut host, &mut client, conn);
    assert!(took >= Duration::from_millis(80), "{took:?}");
}

#[test]
fn a_restarted_session_simulates_the_values_of_its_own_start() {
    let [mut server, mut client] = peers(LaunchValues::default(), LaunchValues::default());
    for (values, least) in [(latency("20"), 40), (latency("60"), 120)] {
        server.0.add_resource(values);
        start_server(&server.0);
        server.0.update();
        let conn = connect(&client.0);
        let took = round_trip(&mut server, &mut client, conn);
        assert!(took >= Duration::from_millis(least), "{took:?} is below {least} ms");
        stop(&mut client.0);
        stop(&mut server.0);
    }
}

#[test]
fn a_background_driver_delivers_a_delayed_message_without_an_update() {
    let fabric = LoopbackFabric::new();
    let mut server = peer(plugin(&fabric, SERVER), latency("30"));
    let mut client = peer(plugin(&fabric, CLIENT), LaunchValues::default());
    server
        .0
        .world
        .resource::<NetSession>()
        .start_server_and_wait(addr(SERVER), START_TIMEOUT)
        .expect("the server starts");
    server.0.update();
    let conn = connect(&client.0);
    round_trip(&mut server, &mut client, conn);

    let sent = Instant::now();
    client.1.send(conn, Numbered { n: 3 }).expect("the client sends");
    let (_, number) = wait_for(|| received(&server.0));
    assert_eq!(number, 3);
    assert!(sent.elapsed() >= Duration::from_millis(30));
}

#[test]
fn a_reply_to_a_client_that_connected_before_the_conditions_applied_is_delayed() {
    let fabric = LoopbackFabric::new();
    let (mut server, reply) = peer(plugin(&fabric, SERVER), latency("40"));
    let (mut client, _) = peer(plugin(&fabric, CLIENT).same_thread(), LaunchValues::default());
    server.add_exclusive_system_to_set(Phase::Update, "reply", move |world| {
        for event in world
            .resource::<EngineEventQueue>()
            .iter_from(EventBlock::VIDEO_NET_MASK, 0)
        {
            if event.record.event_id == EventId::NET_CONNECTED.value() {
                let conn = ConnectionId(event.record.source_id);
                reply.send(conn, Numbered { n: 1 }).expect("the server replies");
            }
        }
    });
    server
        .world
        .resource::<NetSession>()
        .start_server_and_wait(addr(SERVER), START_TIMEOUT)
        .expect("the server starts");
    connect(&client);
    wait_for(|| {
        client.update();
        let stats = server.world.resource::<NetSession>().stats();
        (stats.connections_opened == 1).then_some(())
    });

    let updated = Instant::now();
    server.update();

    let (_, number) = wait_for(|| {
        client.update();
        received(&client)
    });
    assert_eq!(number, 1);
    assert!(updated.elapsed() >= Duration::from_millis(40));
}

#[test]
fn conditions_that_find_the_command_queue_full_follow_before_the_frame_ends() {
    let [mut server, mut client] = peers(latency("40"), LaunchValues::default());
    start_server(&server.0);
    while server.1.send(ConnectionId(u64::MAX), Numbered { n: 0 }).is_ok() {}

    let log = log_of(|| server.0.update());

    assert_eq!(log.matches(SIMULATES).count(), 1, "{log}");
    let conn = connect(&client.0);
    let took = round_trip(&mut server, &mut client, conn);
    assert!(took >= Duration::from_millis(80), "{took:?}");
}

#[test]
fn each_start_logs_its_conditions_and_the_keys_it_cannot_use_once() {
    let [(mut server, _), _] = peers(
        launch_values(&[
            ("net.sim.latency", "s3cret"),
            ("net.sim.jitter", "5"),
            ("net.sim.loss", "2.5"),
        ]),
        LaunchValues::default(),
    );
    let log = log_of(|| server.update());
    assert!(!log.contains("net.sim."), "no session started: {log}");

    let log = log_of(|| {
        start_server(&server);
        server.update();
        server.update();
    });
    assert_eq!(log.matches("ERROR").count(), 1, "{log}");
    assert_eq!(log.matches("`net.sim.latency` needs").count(), 1, "{log}");
    assert_eq!(log.matches(SIMULATES).count(), 1, "{log}");
    assert!(log.contains("latency_ms=0 jitter_ms=5 loss_percent=2.5"), "{log}");
    assert!(!log.contains("s3cret"), "{log}");

    stop(&mut server);
    server.add_resource(latency("30"));
    let log = log_of(|| {
        start_server(&server);
        server.update();
        server.update();
    });
    assert_eq!(log.matches("ERROR").count(), 0, "{log}");
    assert_eq!(log.matches(SIMULATES).count(), 1, "{log}");
    assert!(log.contains("latency_ms=30 jitter_ms=0 loss_percent=0"), "{log}");
}

#[test]
fn a_session_that_simulates_nothing_logs_nothing_about_it() {
    let zero = [("net.sim.latency", "0"), ("net.sim.jitter", "0"), ("net.sim.loss", "0")];
    for values in [LaunchValues::default(), launch_values(&zero)] {
        let [(mut server, _), _] = peers(values, LaunchValues::default());
        let log = log_of(|| {
            start_server(&server);
            server.update();
        });
        assert!(!log.contains(SIMULATES), "{log}");
        assert!(!log.contains("ERROR"), "{log}");
    }
}

#[test]
fn a_session_that_stopped_before_an_update_simulates_nothing() {
    let [(mut server, _), _] = peers(latency("30"), LaunchValues::default());
    let log = log_of(|| {
        start_server(&server);
        stop(&mut server);
        server.update();
    });
    assert!(!log.contains(SIMULATES), "{log}");
}

#[test]
fn a_world_without_launch_values_simulates_nothing() {
    let mut app = App::new();
    app.add_plugin(plugin(&LoopbackFabric::new(), SERVER).same_thread());
    let log = log_of(|| {
        start_server(&app);
        app.update();
    });
    assert!(!log.contains(SIMULATES), "{log}");
}
