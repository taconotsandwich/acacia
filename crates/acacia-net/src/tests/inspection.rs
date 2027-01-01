use crate::SessionRole;
use acacia_app::engine::{LaunchKey, LaunchValuesState};
use acacia_app::{App, LaunchValues};
use acacia_inspection::{InspectionRegistry, InspectionRequest, InspectionUnavailable, PlaySessionId};

use super::*;
use crate::NetPlugin;
use crate::core::transport::TransportChoice;
use crate::core::transport::loopback::LoopbackFabric;

#[test]
fn inspection_preserves_each_session_role() {
    for (role, snapshot) in [
        (SessionRole::Offline, NetSessionRoleSnapshot::Offline),
        (SessionRole::Client, NetSessionRoleSnapshot::Client),
        (SessionRole::Server, NetSessionRoleSnapshot::Server),
        (SessionRole::Host, NetSessionRoleSnapshot::Host),
    ] {
        assert_eq!(NetSessionRoleSnapshot::from(role), snapshot);
    }
}

#[test]
fn registered_net_provider_snapshots_session_and_validation_stats() {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(NetPlugin::new());
    let registry = InspectionRegistry::from_world(&app.world);
    assert!(registry.domains().contains(&NET_INSPECTION_DOMAIN));

    #[cfg(feature = "replication")]
    app.add_resource(crate::authority::ValidationStats {
        passes: 7,
        clamped: 3,
        rejected: 1,
        ..Default::default()
    });

    let session = PlaySessionId::fresh();
    let reply = registry
        .answer_capture(
            Some(session),
            4,
            InspectionRequest {
                session,
                domain: NET_INSPECTION_DOMAIN.to_owned(),
                query: Vec::new(),
            },
            &app.world,
        )
        .expect("net capture succeeds");
    let snapshot = decode_net_inspection(&reply.records[0].payload).unwrap();
    assert!(snapshot.has_session);
    assert_eq!(snapshot.session_role, NetSessionRoleSnapshot::Offline);
    assert_eq!(snapshot.session_state, NetSessionStateSnapshot::Stopped);
    assert!(snapshot.stats.is_some());

    #[cfg(feature = "replication")]
    {
        let val = snapshot.validation.as_ref().expect("validation stats present");
        assert_eq!(val.passes, 7);
        assert_eq!(val.clamped, 3);
        assert_eq!(val.rejected, 1);
    }
}

#[test]
fn inspection_preserves_each_transport_kind() {
    for (kind, snapshot) in [
        (NetworkTransportKind::Quic, Some(NetTransportKindSnapshot::Quic)),
        (
            NetworkTransportKind::WebSocket,
            Some(NetTransportKindSnapshot::WebSocket),
        ),
        (NetworkTransportKind::Unspecified, None),
        (NetworkTransportKind::MultipleListeners, None),
    ] {
        assert_eq!(NetTransportKindSnapshot::of(kind), snapshot);
    }
}

const SERVER: &str = "127.0.0.1:1";
const CLIENTS: [&str; 2] = ["127.0.0.1:2", "127.0.0.1:3"];

const NOT_RUNNING: &str = "missing runtime state: the network session is not running";
const QUEUE_FULL: &str = "backpressure: outbound queue full";

/// Launch values that set each condition, and what a session makes of them.
const LAUNCH: [(&str, &str); 3] = [
    ("net.sim.latency", "120"),
    ("net.sim.jitter", "15"),
    ("net.sim.loss", "2.5"),
];
const LAUNCHED: NetLinkConditionsSnapshot = conditions(120, 15, 2.5);

const fn conditions(latency_ms: u32, jitter_ms: u32, loss_percent: f32) -> NetLinkConditionsSnapshot {
    NetLinkConditionsSnapshot {
        latency_ms,
        jitter_ms,
        loss_percent,
    }
}

const fn set(latency_ms: Option<u32>, jitter_ms: Option<u32>, loss_percent: Option<f32>) -> NetInspectionCommand {
    NetInspectionCommand::SetLinkConditions {
        latency_ms,
        jitter_ms,
        loss_percent,
    }
}

/// An app at `address` whose session has not started.
fn app(fabric: &LoopbackFabric, address: &str, launch: &[(&str, &str)]) -> App {
    let mut values = LaunchValues::default();
    for (key, value) in launch {
        LaunchValuesState::of_mut(&mut values).set(LaunchKey::new(key).expect("a valid key"), *value);
    }
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(TransportChoice::Loopback {
                fabric: fabric.clone(),
                local: address.parse().unwrap(),
            })
            .same_thread(),
    );
    app.add_resource(values);
    app
}

fn session(app: &App) -> impl std::ops::Deref<Target = NetSession> + '_ {
    app.world.resource::<NetSession>()
}

/// An app whose server starts with the next update.
fn starting_server(launch: &[(&str, &str)]) -> App {
    let app = app(&LoopbackFabric::new(), SERVER, launch);
    session(&app)
        .start_authority_at(SessionRole::Server, SERVER.parse().unwrap(), None)
        .unwrap();
    app
}

fn request(query: Vec<u8>) -> InspectionRequest {
    InspectionRequest {
        session: PlaySessionId::fresh(),
        domain: NET_INSPECTION_DOMAIN.to_owned(),
        query,
    }
}

/// The record in `reply`, or why there is none.
fn record(reply: acacia_inspection::InspectionReply) -> Result<NetInspection, String> {
    match reply {
        Ok(snapshot) => {
            let [record] = snapshot.records.as_slice() else {
                panic!("unexpected records {:?}", snapshot.records);
            };
            Ok(decode_net_inspection(&record.payload).unwrap())
        }
        Err(InspectionUnavailable::ProviderFailed { domain, detail }) => {
            assert_eq!(domain, NET_INSPECTION_DOMAIN);
            Err(detail)
        }
        Err(other) => panic!("unexpected answer {other}"),
    }
}

fn capture(app: &App) -> NetInspection {
    let request = request(Vec::new());
    let registry = InspectionRegistry::from_world(&app.world);
    record(registry.answer_capture(Some(request.session), 0, request, &app.world)).expect("a capture succeeds")
}

fn send(app: &mut App, command: Vec<u8>) -> Result<NetInspection, String> {
    let request = request(command);
    let registry = InspectionRegistry::from_world(&app.world);
    record(registry.answer_command(Some(request.session), 0, request, &mut app.world))
}

fn command(app: &mut App, command: NetInspectionCommand) -> Result<NetInspection, String> {
    send(app, encode_net_inspection_command(&command).unwrap())
}

fn fill_command_queue(app: &App) {
    while session(app).disconnect(ConnectionId(u64::MAX)).is_ok() {}
}

#[test]
fn a_command_changes_the_conditions_it_names_and_answers_with_the_record() {
    let mut app = starting_server(&LAUNCH);
    app.update();
    assert_eq!(capture(&app).link_conditions, LAUNCHED);

    for (change, expected) in [
        (set(None, None, None), LAUNCHED),
        (set(Some(40), None, None), conditions(40, 15, 2.5)),
        (set(None, Some(7), None), conditions(40, 7, 2.5)),
        (set(None, None, Some(0.5)), conditions(40, 7, 0.5)),
        (
            set(Some(10_000), Some(10_000), Some(99.5)),
            conditions(10_000, 10_000, 99.5),
        ),
        (set(Some(0), Some(0), Some(0.0)), conditions(0, 0, 0.0)),
    ] {
        let answer = command(&mut app, change).expect("the session runs");
        assert_eq!(answer.link_conditions, expected, "{change:?}");
        assert_eq!(answer, capture(&app), "{change:?}");
        app.update();
        assert_eq!(capture(&app).link_conditions, expected, "{change:?}");
    }
}

#[test]
fn a_command_in_the_frame_of_a_start_changes_the_launch_values() {
    let mut app = starting_server(&LAUNCH);
    assert_eq!(
        capture(&app).link_conditions,
        NetLinkConditionsSnapshot::default(),
        "the session was given nothing yet"
    );

    let answer = command(&mut app, set(None, Some(7), None)).expect("the session starts");

    assert_eq!(answer.link_conditions, conditions(120, 7, 2.5));
    app.update();
    assert_eq!(capture(&app).link_conditions, conditions(120, 7, 2.5));
}

#[test]
fn a_command_outside_the_limits_is_refused_and_changes_nothing() {
    let mut app = starting_server(&LAUNCH);
    app.update();
    let time = "needs a whole number of milliseconds from 0 to 10000";
    let loss = "needs a percentage from 0 to below 100";
    for (change, key, form) in [
        (set(Some(10_001), None, None), "net.sim.latency", time),
        (set(Some(40), Some(10_001), None), "net.sim.jitter", time),
        (set(Some(40), Some(7), Some(100.0)), "net.sim.loss", loss),
        (set(None, None, Some(-0.5)), "net.sim.loss", loss),
        (set(None, None, Some(f32::NAN)), "net.sim.loss", loss),
    ] {
        let error = command(&mut app, change).expect_err("the command is refused");
        assert!(error.starts_with("invalid inspection command: "), "{error}");
        assert!(error.contains(&format!("`{key}` {form}")), "{error}");
        assert_eq!(capture(&app).link_conditions, LAUNCHED, "{change:?}");
    }
}

#[test]
fn a_payload_that_is_no_command_is_refused_and_changes_nothing() {
    #[derive(Serialize)]
    enum Other {
        SetLinkConditions {
            latency_ms: Option<u32>,
            jitter_ms: Option<u32>,
            loss_percent: Option<f32>,
            reorder_percent: Option<f32>,
        },
        DropLink,
    }

    let mut app = starting_server(&LAUNCH);
    app.update();
    let whole = encode_net_inspection_command(&set(Some(40), Some(7), Some(0.5))).unwrap();
    let encode = |command: &Other| typed_payload::encode(NET_INSPECTION_COMMAND_PAYLOAD, command).unwrap();
    let unknown_field = Other::SetLinkConditions {
        latency_ms: Some(40),
        jitter_ms: Some(7),
        loss_percent: Some(0.5),
        reorder_percent: Some(1.0),
    };
    for (name, payload) in [
        ("nothing", Vec::new()),
        ("no typed payload", b"latency=40".to_vec()),
        ("a truncated command", whole[..whole.len() - 1].to_vec()),
        ("an unknown field", encode(&unknown_field)),
        ("an unknown command", encode(&Other::DropLink)),
        (
            "a record",
            typed_payload::encode(NET_INSPECTION_PAYLOAD, &NetInspection::default()).unwrap(),
        ),
    ] {
        let error = send(&mut app, payload).expect_err(name);
        assert!(error.starts_with("invalid inspection command: "), "{name}: {error}");
        assert_eq!(capture(&app).link_conditions, LAUNCHED, "{name}");
    }
}

#[test]
fn a_command_needs_a_running_session() {
    let change = set(Some(40), None, None);
    let mut world = World::new();
    let payload = encode_net_inspection_command(&change).unwrap();
    let error = NetInspectionProvider.command(&mut world, &payload).unwrap_err();
    assert_eq!(error.to_string(), NOT_RUNNING, "a world without networking");

    let mut app = app(&LoopbackFabric::new(), SERVER, &LAUNCH);
    app.update();
    assert_eq!(command(&mut app, change), Err(NOT_RUNNING.to_owned()), "before a start");

    session(&app)
        .start_authority_at(SessionRole::Server, SERVER.parse().unwrap(), None)
        .unwrap();
    app.update();
    assert_eq!(
        command(&mut app, change).unwrap().link_conditions,
        conditions(40, 15, 2.5)
    );

    session(&app).stop().unwrap();
    for state in [NetSessionStateSnapshot::Stopping, NetSessionStateSnapshot::Stopped] {
        assert_eq!(command(&mut app, change), Err(NOT_RUNNING.to_owned()), "{state:?}");
        let record = capture(&app);
        assert_eq!(record.session_state, state);
        assert_eq!(
            record.link_conditions,
            NetLinkConditionsSnapshot::default(),
            "{state:?}"
        );
        app.update();
    }
}

#[test]
fn a_command_that_finds_the_queue_full_is_refused_and_changes_nothing() {
    let mut app = starting_server(&LAUNCH);
    let change = set(Some(40), None, None);

    fill_command_queue(&app);
    assert_eq!(command(&mut app, change), Err(QUEUE_FULL.to_owned()));
    assert_eq!(capture(&app).link_conditions, NetLinkConditionsSnapshot::default());
    app.update();
    assert_eq!(capture(&app).link_conditions, LAUNCHED);

    fill_command_queue(&app);
    assert_eq!(command(&mut app, change), Err(QUEUE_FULL.to_owned()));
    assert_eq!(capture(&app).link_conditions, LAUNCHED);
    app.update();
    assert_eq!(capture(&app).link_conditions, LAUNCHED);
    assert_eq!(
        command(&mut app, change).unwrap().link_conditions,
        conditions(40, 15, 2.5)
    );
}

#[test]
fn a_session_that_starts_again_reads_its_launch_values() {
    let mut app = starting_server(&LAUNCH);
    app.update();
    let answer = command(&mut app, set(Some(40), Some(7), Some(0.5))).unwrap();
    assert_eq!(answer.link_conditions, conditions(40, 7, 0.5));
    session(&app).stop().unwrap();
    app.update();

    session(&app)
        .start_authority_at(SessionRole::Server, SERVER.parse().unwrap(), None)
        .unwrap();
    app.update();

    let record = capture(&app);
    assert_eq!(record.generation, answer.generation + 1);
    assert_eq!(record.link_conditions, LAUNCHED);
}

/// Update every app until each has as many connections as `expected` says.
fn connect(apps: &mut [App], expected: &[usize]) {
    for _ in 0..16 {
        apps.iter_mut().for_each(App::update);
        if apps
            .iter()
            .zip(expected)
            .all(|(app, expected)| session(app).connections().len() == *expected)
        {
            return;
        }
    }
    panic!("the clients did not connect");
}

/// How a session starts to take clients, with the role it then has.
type Start = (NetSessionRoleSnapshot, fn(&NetSession));

#[test]
fn a_server_and_a_host_record_both_of_their_clients_and_a_client_its_server() {
    let starts: [Start; 2] = [
        (NetSessionRoleSnapshot::Server, |session| {
            session
                .start_authority_at(SessionRole::Server, SERVER.parse().unwrap(), None)
                .unwrap();
        }),
        (NetSessionRoleSnapshot::Host, |session| {
            session
                .start_authority_at(SessionRole::Host, SERVER.parse().unwrap(), None)
                .unwrap();
        }),
    ];
    for (role, start) in starts {
        let fabric = LoopbackFabric::new();
        let mut apps = [SERVER, CLIENTS[0], CLIENTS[1]].map(|address| app(&fabric, address, &[]));
        start(&session(&apps[0]));
        apps[0].update();
        for client in &apps[1..] {
            session(client).start_client_at(SERVER.parse().unwrap(), None).unwrap();
        }
        assert_eq!(capture(&apps[1]).connections, [], "the client only dials");
        connect(&mut apps, &[2, 1, 1]);

        let known = session(&apps[0]).connections();
        let [server, clients @ ..] = &mut apps;
        let record = command(server, set(Some(40), None, None)).unwrap();
        assert_eq!(record.session_role, role);
        assert_eq!(record.link_conditions, conditions(40, 0, 0.0));
        assert_eq!(record.connected_peers, 2);
        let ids: Vec<u64> = record.connections.iter().map(|connection| connection.id).collect();
        assert_eq!(ids, known.iter().map(|conn| conn.0).collect::<Vec<_>>());
        let mut addresses: Vec<String> = record
            .connections
            .iter()
            .map(|connection| connection.address.to_string())
            .collect();
        addresses.sort();
        assert_eq!(addresses, CLIENTS);

        for client in clients.iter_mut() {
            let conn = session(client).connections()[0];
            let record = command(client, set(None, Some(7), None)).unwrap();
            assert_eq!(record.session_role, NetSessionRoleSnapshot::Client);
            assert_eq!(record.link_conditions, conditions(0, 7, 0.0));
            let expected = NetConnectionSnapshot {
                id: conn.0,
                address: SERVER.parse().unwrap(),
                transport: None,
            };
            assert_eq!(record.connections, [expected]);
        }

        let left = session(server).connections()[0];
        session(server).disconnect(left).unwrap();
        server.update();
        let record = capture(server);
        let [remaining] = record.connections.as_slice() else {
            panic!("unexpected connections {:?}", record.connections);
        };
        assert_eq!(remaining.id, known[1].0);
    }
}
