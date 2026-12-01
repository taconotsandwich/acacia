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
use crate::EnvOverrides;

struct DummyProvider;
impl InspectionProvider for DummyProvider {
    fn domain(&self) -> &str {
        "test.runtime.remote"
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let paused = world.get_resource::<Time>().as_deref().is_some_and(Time::paused);
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload: vec![u8::from(paused)],
        }])
    }
}

#[test]
fn plugin_stays_inert_when_unconfigured() {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(RemoteInspectionPlugin::default());
    assert!(app.world.get_resource::<RemoteInspectionServer>().is_none());
    install_from_boot(&mut app, &EnvOverrides::default());
    assert!(app.world.get_resource::<RemoteInspectionServer>().is_none());
}

#[test]
fn cli_args_and_env_overrides_resolve_inspect_config() {
    assert_eq!(
        parse_inspect_from_args(["game".into(), "--inspect".into()]),
        Some("127.0.0.1:0".to_owned())
    );
    assert_eq!(
        parse_inspect_from_args(["game".into(), "--inspect=127.0.0.1:9100".into()]),
        Some("127.0.0.1:9100".to_owned())
    );
    assert_eq!(
        parse_inspect_from_args(["game".into(), "--inspect".into(), "127.0.0.1:9200".into()]),
        Some("127.0.0.1:9200".to_owned())
    );
    assert_eq!(
        parse_inspect_from_args(["game".into(), "--inspect".into(), "--other".into()]),
        Some("127.0.0.1:0".to_owned())
    );

    let hex = InspectToken::generate().to_hex();
    let overrides = EnvOverrides::read(|name| match name {
        EnvOverrides::INSPECT_LISTEN => Some("127.0.0.1:0".into()),
        EnvOverrides::INSPECT_TOKEN => Some(hex.clone().into()),
        _ => None,
    });
    let cfg = resolve_inspect_config(&overrides, ["game".into()])
        .unwrap()
        .expect("config");
    assert_eq!(cfg.token.to_hex(), hex);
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

    // Install server manually with custom registry so test provider exists even in isolated bin.
    let session = PlaySessionId::fresh();
    let mut registry = acacia_inspection::InspectionRegistry::from_linked();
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
