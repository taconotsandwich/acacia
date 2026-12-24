#[cfg(feature = "acacia-networking")]
use acacia_net::NetSession;
#[cfg(all(feature = "acacia-networking", any(feature = "scripting", feature = "scripting-rs")))]
use acacia_net::ReplicationStatus;

use super::*;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-animation2d"))]
#[test]
fn the_behavior_package_registers_the_animation_tasks_of_the_build() {
    let mut app = App::new();
    let config = RuntimeConfig {
        engine_packages: vec!["acacia-behavior".to_string()],
        ..RuntimeConfig::default()
    };

    add_domain_plugins(&mut app, &config);

    let task_types = acacia_behavior_animation::task_types();
    assert!(!task_types.is_empty());
    let set = app
        .world
        .get_resource_mut::<acacia_behavior::engine::NativeTaskSet>()
        .expect("the behavior package inserts the task set");
    for task_type in task_types {
        let id = task_type.id().to_string();
        assert!(set.register(task_type).is_err(), "'{id}' was not registered");
    }
    app.shutdown().expect("behavior package shutdown");
}

#[cfg(feature = "acacia-networking")]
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
    assert!(app.world.get_resource::<ReplicationStatus>().is_some());
    assert!(
        app.world
            .get_resource::<acacia_net::interest::InterestTracker>()
            .is_some()
    );
    app.shutdown().expect("network package shutdown");
}
