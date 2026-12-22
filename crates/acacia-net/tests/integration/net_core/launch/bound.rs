//! What a session listens on, and the launch values it publishes.

use super::*;
use acacia_net::NetworkEndpoint;
use acacia_net::engine::{loopback_transport, session_status};

#[cfg(feature = "quic")]
mod quic;
#[cfg(feature = "websocket")]
mod websocket;

/// The key that `LISTENER` is published under.
const BOUND_KEY: &str = if cfg!(feature = "quic") {
    "net.bound.quic"
} else {
    "net.bound.ws"
};

fn app_with_launch_values() -> App {
    let mut app = app();
    app.add_resource(LaunchValues::default());
    app
}

fn options(listen: &str) -> NetworkServerOptions {
    server_options(&[("net.listen", listen), ("net.quic.identity", "dev")]).expect("the launch values are complete")
}

/// Start a server on `listen`, and return what it bound.
fn listen(app: &App, listen: &str) -> Vec<NetworkEndpoint> {
    let session = app.world.resource::<NetSession>();
    session
        .start_server_with_options(options(listen), START_TIMEOUT)
        .expect("the server starts");
    session.bound_endpoints()
}

/// The keys and values published since the last call.
fn published(app: &mut App) -> Vec<(String, String)> {
    app.world
        .get_resource_mut::<LaunchValues>()
        .expect("the world has launch values")
        .drain_published()
        .map(|published| (published.key.to_string(), published.value))
        .collect()
}

#[test]
fn each_start_publishes_what_it_bound_once() {
    let mut app = app_with_launch_values();
    app.update();
    assert!(
        published(&mut app).is_empty(),
        "a session that never started is bound to nothing"
    );

    for _ in 0..2 {
        let bound = listen(&app, LISTENER);
        assert_eq!(bound.len(), 1);
        assert_eq!(bound[0].host(), "127.0.0.1");
        assert_ne!(bound[0].port(), 0);
        app.update();
        let text = bound[0].to_string();
        assert_eq!(published(&mut app)[0], (BOUND_KEY.to_owned(), text.clone()));
        assert_eq!(app.world.resource::<LaunchValues>().get(BOUND_KEY), Some(text.as_str()));

        app.update();
        assert!(published(&mut app).is_empty(), "one start publishes once");

        app.world.resource::<NetSession>().stop().expect("the session stops");
        app.update();
        assert!(published(&mut app).is_empty(), "a stopped session publishes nothing");
    }
}

#[test]
fn a_host_is_bound_until_it_is_told_to_stop() {
    let mut app = app();
    let session = |app: &App| app.world.resource::<NetSession>().bound_endpoints();
    assert!(session(&app).is_empty());

    app.world
        .resource::<NetSession>()
        .start_host_with_options(options(LISTENER), START_TIMEOUT)
        .expect("the host starts");
    assert_eq!(session(&app).len(), 1);

    app.world.resource::<NetSession>().stop().expect("the session stops");
    assert!(session(&app).is_empty(), "a stopping session no longer listens");
    app.update();
    assert!(session(&app).is_empty());
}

#[test]
fn a_session_that_stopped_before_an_update_publishes_nothing() {
    let mut app = app_with_launch_values();
    listen(&app, LISTENER);
    app.world.resource::<NetSession>().stop().expect("the session stops");

    app.update();

    assert!(published(&mut app).is_empty());
}

#[test]
fn a_world_without_launch_values_publishes_once_it_has_them() {
    let mut app = app();
    let bound = listen(&app, LISTENER);
    app.update();
    assert!(app.world.get_resource::<LaunchValues>().is_none());

    app.add_resource(LaunchValues::default());
    app.update();

    assert_eq!(published(&mut app)[0], (BOUND_KEY.to_owned(), bound[0].to_string()));
}

#[test]
fn an_in_memory_server_publishes_nothing() {
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(LoopbackFabric::new(), addr(6500)))
            .same_thread(),
    );
    app.add_resource(LaunchValues::default());
    app.world.resource::<NetSession>().start_server(addr(6500)).unwrap();

    app.update();

    assert_eq!(
        session_status(&app.world.resource::<NetSession>()).state,
        SessionState::Listening
    );
    assert!(published(&mut app).is_empty());
}

#[test]
fn no_launch_key_starts_a_session() {
    let mut app = app();
    app.add_resource(launch_values(&[
        ("net.listen", LISTENER),
        ("net.quic.identity", "dev"),
        ("net.connect", "quic://127.0.0.1:7777"),
        ("net.bound.quic", "quic://127.0.0.1:7777"),
        ("net.bound.ws", "ws://127.0.0.1:7777/"),
    ]));

    app.update();

    assert_eq!(
        session_status(&app.world.resource::<NetSession>()).state,
        SessionState::Stopped
    );
    assert!(published(&mut app).is_empty());
}
