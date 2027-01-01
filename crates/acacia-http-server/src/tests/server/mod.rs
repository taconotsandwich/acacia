use acacia_app::engine::{LaunchKey, LaunchValuesState};

use super::*;
use crate::HttpServerOptions;

#[test]
fn plugin_is_inert_until_start() {
    let mut app = App::new();
    app.add_plugin(HttpPlugin::new());
    let server = app.world.resource::<HttpServer>();
    assert_eq!(server.status().state, HttpServerState::Stopped);
}

/// An app with a stopped server and, when `launch` is set, launch values.
fn app_with_server(launch: bool) -> (App, HttpServer) {
    let mut app = App::new();
    if launch {
        app.add_resource(LaunchValues::default());
    }
    let plugin = HttpPlugin::new();
    let server = plugin.server();
    app.add_plugin(plugin);
    (app, server)
}

fn start(server: &HttpServer) -> SocketAddr {
    server
        .start(HttpServerOptions::new((std::net::Ipv4Addr::LOCALHOST, 0).into()))
        .expect("the server starts")
        .bound_addr
}

/// The lines the host prints for what was published since the last call.
fn published(app: &mut App) -> Vec<String> {
    let mut values = app
        .world
        .get_resource_mut::<LaunchValues>()
        .expect("the world has launch values");
    LaunchValuesState::of_mut(&mut values)
        .drain_published()
        .map(|value| value.to_string())
        .collect()
}

#[test]
fn each_start_publishes_the_bound_address_once() {
    let (mut app, server) = app_with_server(true);
    app.update();
    assert!(
        published(&mut app).is_empty(),
        "a server that never started has no address"
    );

    for _ in 0..2 {
        let address = start(&server);
        assert_ne!(address.port(), 0);
        app.update();
        assert_eq!(published(&mut app), [format!("acacia:published http.bound={address}")]);
        let text = address.to_string();
        assert_eq!(
            app.world.resource::<LaunchValues>().get("http.bound"),
            Some(text.as_str())
        );

        app.update();
        assert!(published(&mut app).is_empty(), "one start publishes once");

        server.stop().expect("the server stops");
        app.update();
        assert!(published(&mut app).is_empty(), "a stopped server publishes nothing");
    }
}

#[test]
fn a_stopping_server_does_not_publish_its_address() {
    let (mut app, server) = app_with_server(true);
    start(&server);
    server.begin_stop().expect("the server is running");

    app.update();

    assert!(published(&mut app).is_empty());
    server.stop().expect("the server stops");
}

#[test]
fn a_world_without_launch_values_runs_the_server_and_publishes_once_it_has_them() {
    let (mut app, server) = app_with_server(false);
    let address = start(&server);
    app.update();
    assert!(app.world.get_resource::<LaunchValues>().is_none());
    assert_eq!(server.status().state, HttpServerState::Running);

    app.add_resource(LaunchValues::default());
    app.update();

    assert_eq!(published(&mut app), [format!("acacia:published http.bound={address}")]);
    server.stop().expect("the server stops");
}

#[test]
fn no_launch_key_starts_a_server() {
    let (mut app, server) = app_with_server(true);
    let mut launch_values = app.world.resource_mut::<LaunchValues>();
    let values = LaunchValuesState::of_mut(&mut launch_values);
    for key in ["http.listen", "http.bound"] {
        values.set(LaunchKey::new(key).expect("a valid key"), "127.0.0.1:0");
    }

    app.update();

    assert_eq!(server.status().state, HttpServerState::Stopped);
    assert!(published(&mut app).is_empty());
}
