use std::net::SocketAddr;
pub(super) use std::time::{Duration, Instant};

use super::Numbered;
pub(super) use acacia_app::engine::{LaunchKey, LaunchValuesState};
pub(super) use acacia_app::{App, LaunchValues};
pub(super) use acacia_net::core::plugin::TransportChoice;
use acacia_net::engine::session_status;
pub(super) use acacia_net::{
    ConnectionId, NetError, NetInbox, NetPlugin, NetSession, Sender, SessionRole, SessionState,
    core::channel::ChannelKind,
    core::transport::loopback::{LoopbackFabric, LoopbackFaults},
};

pub(super) const START_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

pub(super) fn launch_values(pairs: &[(&str, &str)]) -> LaunchValues {
    let mut values = LaunchValues::default();
    for (key, value) in pairs {
        LaunchValuesState::of_mut(&mut values).set(LaunchKey::new(key).expect("a valid key"), *value);
    }
    values
}

/// An app that can send and receive `Numbered`, and its sender.
pub(super) fn peer(plugin: NetPlugin, values: LaunchValues) -> (App, Sender<Numbered>) {
    let mut app = App::new();
    let sender = plugin.bidir::<Numbered>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);
    app.add_resource(values);
    (app, sender.get())
}

pub(super) fn received(app: &App) -> Option<(ConnectionId, u32)> {
    app.world
        .resource::<NetInbox<Numbered>>()
        .drain()
        .pop()
        .map(|(from, _, message)| (from, message.n))
}

/// Call `poll` until it finds what it looks for.
pub(super) fn wait_for<T>(mut poll: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if let Some(found) = poll() {
            return found;
        }
        assert!(Instant::now() < deadline, "nothing happened in {START_TIMEOUT:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Update both apps until `poll` finds what it looks for.
pub(super) fn drive<T>(server: &mut App, client: &mut App, mut poll: impl FnMut(&App, &App) -> Option<T>) -> T {
    wait_for(|| {
        server.update();
        client.update();
        poll(server, client)
    })
}

/// How long a number takes from the client, which knows the server as `conn`,
/// to the server and back.
pub(super) fn round_trip(
    (server, reply): &mut (App, Sender<Numbered>),
    (client, send): &mut (App, Sender<Numbered>),
    conn: ConnectionId,
) -> Duration {
    drive(server, client, |_, client| {
        let state = session_status(&client.world.resource::<NetSession>()).state;
        (state == SessionState::Running).then_some(())
    });
    let sent = Instant::now();
    send.send(conn, Numbered { n: 1 }).expect("the client sends");
    let (from, number) = drive(server, client, |server, _| received(server));
    assert_eq!(number, 1);
    reply.send(from, Numbered { n: 2 }).expect("the server replies");
    let (_, number) = drive(server, client, |_, client| received(client));
    assert_eq!(number, 2);
    sent.elapsed()
}
