#[cfg(any(feature = "scripting", feature = "scripting-rs"))]
use acacia_net::EcsIrReplicationStatus;
use acacia_net::NetSession;

use super::*;

#[test]
fn network_package_installs_an_inert_world_session() {
    let mut app = App::new();
    let config = RuntimeConfig {
        engine_packages: vec!["acacia-networking".to_string()],
        ..RuntimeConfig::default()
    };

    add_domain_plugins(&mut app, &config);

    {
        let session = app.world.resource::<NetSession>();
        assert_eq!(
            acacia_net::engine::session_status(&session),
            acacia_net::SessionStatus::default()
        );
    }
    #[cfg(any(feature = "scripting", feature = "scripting-rs"))]
    assert!(app.world.get_resource::<EcsIrReplicationStatus>().is_some());
    assert!(
        app.world
            .get_resource::<acacia_net::interest::InterestTracker>()
            .is_some()
    );
    app.shutdown().expect("network package shutdown");
}
