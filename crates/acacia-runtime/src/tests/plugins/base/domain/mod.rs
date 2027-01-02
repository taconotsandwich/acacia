#[cfg(feature = "acacia-networking")]
use acacia_net::NetSession;
#[cfg(all(feature = "acacia-networking", any(feature = "scripting", feature = "scripting-rs")))]
use acacia_net::ReplicationStatus;

use super::*;

/// The animation tasks in the world of a project that enables `packages`.
#[cfg(all(
    feature = "acacia-behavior",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d"
))]
fn registered_animation_tasks(packages: &[&str]) -> Vec<String> {
    let mut app = App::new();
    let config = RuntimeConfig {
        engine_packages: packages.iter().map(|package| (*package).to_string()).collect(),
        ..RuntimeConfig::default()
    };

    add_domain_plugins(&mut app, &config);

    let mut set = app
        .world
        .get_resource_mut::<acacia_behavior::engine::NativeTaskSet>()
        .expect("the behavior package inserts the task set");
    let registered = acacia_behavior_animation::task_types(|_| true)
        .into_iter()
        .map(|task_type| (task_type.id().to_string(), set.register(task_type)))
        .filter(|(_, registration)| registration.is_err())
        .map(|(id, _)| id)
        .collect();
    app.shutdown().expect("behavior package shutdown");
    registered
}

#[cfg(all(
    feature = "acacia-behavior",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d"
))]
#[test]
fn a_world_has_the_animation_tasks_of_the_packages_its_project_enables() {
    let shared = ["acacia.animation.stop-playback", "acacia.animation.wait-for-playback"];
    let sprite = [
        "acacia.animation2d.observe-finished",
        "acacia.animation2d.observe-frame",
        "acacia.animation2d.play-sprite-clip",
        "acacia.animation2d.play-track-clip",
    ];
    let graph = [
        "acacia.animation2d.observe-montage-slot",
        "acacia.animation2d.observe-tag",
        "acacia.animation2d.play-montage",
        "acacia.animation2d.play-state",
        "acacia.animation2d.queue-state",
        "acacia.animation2d.set-bool",
        "acacia.animation2d.set-int",
        "acacia.animation2d.set-float",
        "acacia.animation2d.fire-trigger",
    ];
    let pose = [
        "acacia.animation3d.observe-montage-slot",
        "acacia.animation3d.observe-tag",
        "acacia.animation3d.play-montage",
        "acacia.animation3d.play-state",
        "acacia.animation3d.queue-state",
        "acacia.animation3d.set-bool",
        "acacia.animation3d.set-int",
        "acacia.animation3d.set-float",
        "acacia.animation3d.set-vector3",
        "acacia.animation3d.fire-trigger",
    ];

    assert_eq!(registered_animation_tasks(&["acacia-behavior"]), Vec::<String>::new());
    assert_eq!(
        registered_animation_tasks(&["acacia-behavior", "acacia-animation2d"]),
        [&shared[..], &sprite, &graph].concat()
    );
    assert_eq!(
        registered_animation_tasks(&["acacia-behavior", "acacia-animation3d"]),
        [&shared[..], &pose].concat()
    );
    assert_eq!(
        registered_animation_tasks(&["acacia-behavior", "acacia-animation2d", "acacia-animation3d"]),
        [&shared[..], &sprite, &graph, &pose].concat()
    );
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
