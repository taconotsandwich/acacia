use std::time::Instant;

use super::*;
use crate::net_core::Numbered;
use acacia_net::{
    ConnectionId, JoinTicketIssuer, NetEvent, NetworkClientOptions, NetworkCredentials, NetworkListener,
    NetworkTransportKind, QuicClientTrust, QuicLocalDevelopmentIdentity, TransportConfig,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

const PIN_KEY: &str = "net.quic.pin";

/// An app that can send and receive `Numbered`, and its sender.
fn peer(values: LaunchValues) -> (App, Sender<Numbered>) {
    let mut app = App::new();
    let plugin = NetPlugin::new().same_thread();
    let sender = plugin.bidir::<Numbered>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);
    app.add_resource(values);
    (app, sender.get())
}

/// Credentials of a new join ticket, because the server redeems each one once.
fn credentials() -> NetworkCredentials {
    JoinTicketIssuer::new(signing_key(), AUDIENCE)
        .and_then(|issuer| issuer.issue([1; 16], Duration::from_secs(60), &[]))
        .expect("a join ticket")
        .create_credentials()
}

fn value(app: &App, key: &str) -> String {
    app.world
        .resource::<LaunchValues>()
        .get(key)
        .expect("the value was published")
        .to_owned()
}

/// Update both apps until `poll` finds what it looks for.
fn drive<T>(server: &mut App, client: &mut App, mut poll: impl FnMut(&App, &App) -> Option<T>) -> T {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        server.update();
        client.update();
        if let Some(found) = poll(server, client) {
            return found;
        }
        assert!(Instant::now() < deadline, "nothing happened in {START_TIMEOUT:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whether the client's dial ended in a connection, once it ended.
fn dialed(client: &App) -> Option<bool> {
    let events = client.world.read_events::<NetEvent>()?;
    events.first().map(|event| matches!(event, NetEvent::Connected { .. }))
}

fn received(app: &App) -> Option<(ConnectionId, u32)> {
    app.world
        .resource::<NetInbox<Numbered>>()
        .drain()
        .pop()
        .map(|(from, _, message)| (from, message.n))
}

/// Whether a client with `trust` connects to `server` at `endpoint`.
fn connects(server: &mut App, endpoint: &NetworkEndpoint, quic_trust: QuicClientTrust) -> bool {
    let mut client = app();
    client
        .world
        .resource::<NetSession>()
        .start_client_with_options(NetworkClientOptions {
            endpoint: endpoint.clone(),
            quic_trust,
            credentials: credentials(),
        })
        .expect("the client starts");
    drive(server, &mut client, |_, client| dialed(client))
}

#[test]
fn a_client_connects_with_the_values_a_server_published() {
    let (mut server, reply) = peer(LaunchValues::default());
    listen(&server, LISTENER);
    server.update();

    let (mut client, send) = peer(launch_values(&[
        ("net.connect", &value(&server, BOUND_KEY)),
        ("net.quic.trust", &format!("pin:{}", value(&server, PIN_KEY))),
    ]));
    let options = NetworkClientOptions::from_launch(&client.world.resource::<LaunchValues>(), credentials())
        .expect("the published values configure a client");
    let conn = client
        .world
        .resource::<NetSession>()
        .start_client_with_options(options)
        .expect("the client starts");
    assert!(drive(&mut server, &mut client, |_, client| dialed(client)));

    send.send(conn, Numbered { n: 7 }).expect("the client sends");
    let (from, number) = drive(&mut server, &mut client, |server, _| received(server));
    assert_eq!(number, 7);
    reply.send(from, Numbered { n: 8 }).expect("the server replies");
    let (_, number) = drive(&mut server, &mut client, |_, client| received(client));
    assert_eq!(number, 8);

    assert!(client.world.resource::<NetSession>().bound_endpoints().is_empty());
    assert!(published(&mut client).is_empty(), "a client listens on nothing");
}

#[test]
fn a_restart_publishes_its_own_endpoint_and_certificate() {
    let mut app = app_with_launch_values();
    let mut certificates = Vec::new();
    for _ in 0..2 {
        let bound = listen(&app, LISTENER);
        app.update();
        let certificate = value(&app, PIN_KEY);
        assert_eq!(
            published(&mut app),
            [
                (BOUND_KEY.to_owned(), bound[0].to_string()),
                (PIN_KEY.to_owned(), certificate.clone()),
            ]
        );
        let trust =
            QuicClientTrust::pinned_certificate("127.0.0.1", URL_SAFE_NO_PAD.decode(&certificate).unwrap()).unwrap();
        assert!(connects(&mut app, &bound[0], trust));
        certificates.push(certificate);

        app.world
            .resource::<NetSession>()
            .stop_and_wait(START_TIMEOUT)
            .expect("the session stops");
    }
    assert_ne!(certificates[0], certificates[1]);
}

#[test]
fn a_client_that_pins_another_certificate_is_refused() {
    let mut server = app_with_launch_values();
    listen(&server, LISTENER);
    server.update();
    let other = QuicLocalDevelopmentIdentity::generate("127.0.0.1").unwrap();
    let values = launch_values(&[
        ("net.connect", &value(&server, BOUND_KEY)),
        (
            "net.quic.trust",
            &format!("pin:{}", URL_SAFE_NO_PAD.encode(other.certificate_der())),
        ),
    ]);
    let options = NetworkClientOptions::from_launch(&values, credentials()).unwrap();

    assert!(!connects(&mut server, &options.endpoint, options.quic_trust));
}

#[test]
fn a_development_certificate_is_valid_for_this_machine_only() {
    let mut server = app_with_launch_values();
    let bound = listen(&server, LISTENER);
    server.update();
    let certificate = URL_SAFE_NO_PAD.decode(value(&server, PIN_KEY)).unwrap();

    for (name, valid) in [
        ("localhost", true),
        ("127.0.0.1", true),
        ("::1", true),
        ("game.example", false),
    ] {
        let trust = QuicClientTrust::pinned_certificate(name, certificate.clone()).unwrap();
        assert_eq!(connects(&mut server, &bound[0], trust), valid, "{name}");
    }
}

#[test]
fn an_identity_set_in_code_replaces_the_one_a_listener_has_and_is_not_published() {
    let [first, second] = [(); 2].map(|()| QuicLocalDevelopmentIdentity::generate("localhost").unwrap());
    let made_in_code = NetworkServerOptions::new(
        vec![NetworkListener::quic(addr(0), first.server_identity())],
        authenticator(),
    )
    .unwrap();

    for options in [made_in_code, options(LISTENER)] {
        let mut server = app_with_launch_values();
        server
            .world
            .resource::<NetSession>()
            .start_server_with_options(options.with_quic_identity(second.server_identity()), START_TIMEOUT)
            .expect("the server starts");
        let bound = server.world.resource::<NetSession>().bound_endpoints();
        server.update();

        assert_eq!(published(&mut server), [(BOUND_KEY.to_owned(), bound[0].to_string())]);
        assert!(connects(&mut server, &bound[0], second.client_trust()));
    }
}

#[test]
fn a_server_started_with_one_transport_is_bound_too() {
    let identity = QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
    let mut server = app_with_launch_values();
    server
        .world
        .resource::<NetSession>()
        .start_server_with(
            addr(0),
            TransportConfig::quic_server_authenticated(identity.server_identity(), authenticator()),
        )
        .expect("the server starts");
    assert!(server.world.resource::<NetSession>().bound_endpoints().is_empty());

    server.update();

    let bound = server.world.resource::<NetSession>().bound_endpoints();
    assert_eq!(bound.len(), 1);
    assert_eq!(bound[0].transport(), NetworkTransportKind::Quic);
    assert_eq!(published(&mut server), [(BOUND_KEY.to_owned(), bound[0].to_string())]);
    assert!(connects(&mut server, &bound[0], identity.client_trust()));
}

#[test]
fn several_listeners_of_one_transport_are_published_as_one_list() {
    let mut app = app_with_launch_values();
    let bound = listen(&app, "quic://127.0.0.1:0,quic://127.0.0.1:0");
    assert_eq!(bound.len(), 2);
    assert_ne!(bound[0].port(), bound[1].port());

    app.update();

    assert_eq!(value(&app, BOUND_KEY), format!("{},{}", bound[0], bound[1]));
    assert_eq!(
        published(&mut app).len(),
        2,
        "one list of endpoints and one certificate"
    );
}

#[cfg(feature = "websocket")]
#[test]
fn listeners_are_bound_in_order_and_published_by_transport() {
    let mut app = app_with_launch_values();
    let bound = listen(&app, "ws://127.0.0.1:0/play,quic://127.0.0.1:0,ws://127.0.0.1:0");
    let transports: Vec<_> = bound.iter().map(NetworkEndpoint::transport).collect();
    assert_eq!(
        transports,
        [
            NetworkTransportKind::WebSocket,
            NetworkTransportKind::Quic,
            NetworkTransportKind::WebSocket
        ]
    );

    app.update();

    assert_eq!(value(&app, "net.bound.quic"), bound[1].to_string());
    assert_eq!(value(&app, "net.bound.ws"), format!("{},{}", bound[0], bound[2]));
}
