use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use acacia_app::{App, FrameDemand, FrameUpdateMode, Time};
use acacia_ecs::{Phase, World};
use acacia_inspection::{
    ConnectionStatus, InspectToken, InspectionProvider, InspectionRecord, InspectionRequest, PlaySessionId,
    RemoteInspectConfig, RemoteInspectionClient, RemoteInspectionServer, identity,
};
use uuid::Uuid;

use super::native::*;
use crate::StartupError;

struct DummyProvider;
impl InspectionProvider for DummyProvider {
    fn domain(&self) -> &str {
        "test.runtime.remote"
    }

    fn capture(
        &self,
        world: &World,
        _query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        let paused = world.get_resource::<Time>().as_deref().is_some_and(Time::paused);
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload: vec![u8::from(paused)],
        }])
    }
}

fn installed(vars: &[(&str, &str)], args: &[&str]) -> App {
    let vars = vars.iter().map(|(name, value)| (name.into(), value.into()));
    let args = std::iter::once("game").chain(args.iter().copied()).map(Into::into);
    let mut app = App::new();
    app.add_resource(crate::launch_values(vars, args).unwrap());
    app.add_plugins(acacia_app::MinimalPlugins);
    install_from_boot(&mut app);
    app
}

fn serves(app: &App, token: &InspectToken) -> bool {
    let endpoint = app.world.resource::<RemoteInspectionServer>().endpoint();
    let client = RemoteInspectionClient::connect(endpoint, token.clone());
    client.wait_connected(Duration::from_secs(3)).is_ok()
}

#[test]
fn plugin_stays_inert_when_unconfigured() {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(RemoteInspectionPlugin::default());
    assert!(app.world.get_resource::<RemoteInspectionServer>().is_none());

    let hex = InspectToken::generate().to_hex();
    for listen in [None, Some(("ACACIA_INSPECT_LISTEN", " "))] {
        let vars: Vec<_> = listen
            .into_iter()
            .chain([("ACACIA_INSPECT_TOKEN", hex.as_str())])
            .collect();
        for args in [&[][..], &["--set", "inspect.listen= "]] {
            let app = installed(&vars, args);
            assert!(app.world.get_resource::<RemoteInspectionServer>().is_none());
            assert!(app.world.get_resource::<StartupError>().is_none());
        }
    }
}

#[test]
fn launch_values_configure_the_server_by_key_and_by_variable_name() {
    let token = InspectToken::generate();
    let hex = token.to_hex();
    let assignment = format!("inspect.token={hex}");
    let variables = [
        ("ACACIA_INSPECT_LISTEN", "127.0.0.1:0"),
        ("ACACIA_INSPECT_TOKEN", hex.as_str()),
    ];
    for (vars, args) in [
        (&variables[..], &[][..]),
        (&variables[1..], &["--inspect"]),
        (&[], &["--set", "inspect.listen=127.0.0.1:0", "--set", &assignment]),
    ] {
        let mut app = installed(vars, args);
        assert!(serves(&app, &token), "{args:?}");
        app.shutdown().unwrap();
    }

    let mut app = installed(&variables[..1], &["--set=inspect.token= "]);
    assert!(app.world.get_resource::<RemoteInspectionServer>().is_some());
    assert!(!serves(&app, &token), "a blank token means a generated one");
    app.shutdown().unwrap();
}

#[test]
fn an_invalid_setting_fails_startup_and_does_not_show_the_token() {
    for (args, message) in [
        (
            &["--inspect", "--set", "inspect.token=hunter2"][..],
            "invalid remote inspection config: invalid inspect token: expected 64 hex characters, got 7",
        ),
        (
            &["--inspect", "somewhere"],
            "invalid remote inspection config: invalid inspect endpoint 'somewhere': ",
        ),
    ] {
        let app = installed(&[], args);
        assert!(app.world.get_resource::<RemoteInspectionServer>().is_none());
        let summary = app.world.resource::<StartupError>().summary();
        assert!(summary.starts_with(message), "{summary}");
        assert!(!summary.contains("hunter2"), "{summary}");
    }
}

#[test]
fn plugin_serves_paused_ondemand_world_over_early_update() {
    let token = InspectToken::generate();
    let config = RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone());
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.world.resource_mut::<Time>().set_paused(true);
    let demand = app.world.resource::<FrameDemand>().clone();
    demand.set_update_mode(FrameUpdateMode::OnDemand);
    demand.take_work();
    let woken = Arc::new(AtomicBool::new(false));
    let woken_flag = Arc::clone(&woken);
    demand.set_waker(move || woken_flag.store(true, Ordering::Relaxed));

    let session = PlaySessionId::fresh();
    let mut registry = acacia_inspection::InspectionRegistry::from_world(&app.world);
    registry.register(DummyProvider);
    let server = RemoteInspectionServer::bind(config, session, registry).unwrap();
    server.attach_frame_demand(demand.clone());
    let server_handle = server.clone();
    let endpoint = server.endpoint();
    app.add_resource(server);
    app.add_exclusive_system(Phase::EarlyUpdate, drain_remote_inspection_system);

    let client = RemoteInspectionClient::connect(endpoint, token);
    assert_eq!(client.wait_connected(Duration::from_secs(3)), Ok(session));
    assert_eq!(client.status(), ConnectionStatus::Connected);

    let pending = client
        .try_capture(InspectionRequest {
            session,
            domain: "test.runtime.remote".to_owned(),
            query: Vec::new(),
        })
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(2);
    while !woken.load(Ordering::Relaxed) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(woken.load(Ordering::Relaxed));
    app.update();
    let snapshot = pending.recv_timeout(Duration::from_secs(2)).expect("reply");
    assert_eq!(snapshot.records[0].payload, vec![1]);

    let missing = client
        .try_capture(InspectionRequest {
            session,
            domain: "nonexistent.domain".to_owned(),
            query: Vec::new(),
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while server_handle.drain(&mut app.world, 1) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        missing.recv_timeout(Duration::from_secs(2)).err(),
        Some(acacia_inspection::InspectionUnavailable::UnknownDomain {
            domain: "nonexistent.domain".to_owned(),
        })
    );
}
