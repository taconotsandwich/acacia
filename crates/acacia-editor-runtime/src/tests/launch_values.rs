//! A session's launch values: where each comes from, which source wins, and
//! the ones a game publishes on its way back.

use std::ffi::OsString;
use std::sync::{Arc, Mutex};

use acacia_app::{App, LaunchValues};
use acacia_ecs::{Phase, World};
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_play::{PlayError, PlayLaunchValue, PlayModeBackend, PlaySessionStart};

use crate::RuntimePlayBackend;
use crate::test_support::{two_root_world, write_test_manifest};

/// A project whose `[launch]` holds `defaults`.
fn project(defaults: &str) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], &format!("[launch]\n{defaults}"));
    project
}

fn vars(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs.iter().map(|(name, value)| (name.into(), value.into())).collect()
}

/// The text of `values`, which their own `Debug` leaves out.
fn text(values: &[PlayLaunchValue]) -> Vec<(&str, &str)> {
    values
        .iter()
        .map(|value| (value.key.as_str(), value.value.as_str()))
        .collect()
}

#[test]
fn a_given_value_wins_over_the_environment_which_wins_over_the_project() {
    let project =
        project("\"net.connect\" = \"project\"\n\"net.listen\" = \"project\"\n\"game.difficulty\" = \"project\"\n");
    let world = minimal_world();
    let given = [PlayLaunchValue::new("net.connect", "given=1")];
    let start = PlaySessionStart {
        launch_values: &given,
        ..PlaySessionStart::new(&world, project.path())
    };

    let values = super::of_session(
        &start,
        vars(&[
            ("ACACIA_NET_CONNECT", "environment"),
            ("ACACIA_NET_LISTEN", "environment"),
        ]),
    )
    .unwrap();

    assert_eq!(values.get("net.connect"), Some("given=1"));
    assert_eq!(values.get("net.listen"), Some("environment"));
    assert_eq!(values.get("game.difficulty"), Some("project"));
    assert_eq!(values.get("net.ticket"), None, "no source names the key");
}

#[test]
fn a_given_blank_value_turns_the_projects_off() {
    let project = project("\"net.connect\" = \"project\"\n");
    let world = minimal_world();
    let given = [PlayLaunchValue::new("net.connect", "")];
    let start = PlaySessionStart {
        launch_values: &given,
        ..PlaySessionStart::new(&world, project.path())
    };

    let values = super::of_session(&start, []).unwrap();

    assert_eq!(values.get("net.connect"), Some(""));
}

#[test]
fn a_key_that_is_none_refuses_the_enter_and_is_named_without_its_value() {
    let project = project("");
    let world = two_root_world();
    let mut backend = RuntimePlayBackend::new(&[]);
    for key in ["ticket", "net.ticket=x", ""] {
        let given = [
            PlayLaunchValue::new("net.connect", "127.0.0.1:7777"),
            PlayLaunchValue::new(key, "s3cret"),
        ];

        let error = backend
            .enter(PlaySessionStart {
                launch_values: &given,
                ..PlaySessionStart::new(&world, project.path())
            })
            .unwrap_err()
            .to_string();

        assert!(error.contains(&format!("launch key {key:?} is not valid")), "{error}");
        assert!(!error.contains("s3cret"), "{error}");
        assert!(!backend.is_active());
    }
}

#[test]
fn a_project_that_cannot_be_read_refuses_the_enter() {
    let project = project("\"NOT A KEY\" = \"s3cret\"\n");
    let world = two_root_world();
    let mut backend = RuntimePlayBackend::new(&[]);

    let error = backend
        .enter(PlaySessionStart::new(&world, project.path()))
        .unwrap_err()
        .to_string();

    assert!(error.contains("the game's launch values"), "{error}");
    assert!(error.contains("NOT A KEY"), "{error}");
    assert!(!error.contains("s3cret"), "{error}");
}

/// The values are in the world before the systems a game installs run, and a
/// value it publishes leaves with the answer to the call it happened in.
#[test]
fn a_session_reads_its_values_and_answers_once_with_each_it_publishes() {
    let project = project("\"game.difficulty\" = \"project\"\n");
    let world = two_root_world();
    let given = [PlayLaunchValue::new("net.connect", "127.0.0.1:7777")];
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut backend = RuntimePlayBackend::new(&[]);
    let start = PlaySessionStart {
        launch_values: &given,
        ..PlaySessionStart::new(&world, project.path())
    };

    let observed = Arc::clone(&seen);
    let entered = backend
        .enter_with(start, move |app: &mut App| {
            let mut values = app.world.resource_mut::<LaunchValues>();
            observed.lock().unwrap().extend([
                values.get("net.connect").map(str::to_owned),
                values.get("game.difficulty").map(str::to_owned),
            ]);
            values.publish("game.entered", "yes").unwrap();
            app.add_exclusive_system(Phase::Update, publish_two_a_frame);
            Ok::<_, PlayError>(())
        })
        .unwrap();
    let stepped = backend.step(2).unwrap();
    backend
        .session
        .as_mut()
        .unwrap()
        .world_mut()
        .insert_resource(StopPublishing);
    let quiet = backend.step(1).unwrap();
    backend.exit().unwrap();

    assert_eq!(
        *seen.lock().unwrap(),
        [Some("127.0.0.1:7777".to_owned()), Some("project".to_owned())]
    );
    assert_eq!(text(&entered.published_values), [("game.entered", "yes")]);
    assert_eq!(
        text(&stepped.published_values),
        [("game.b", "1"), ("game.a", "1"), ("game.b", "1"), ("game.a", "1")],
        "in the order they were published"
    );
    assert_eq!(text(&quiet.published_values), []);
}

struct StopPublishing;

impl acacia_ecs::Resource for StopPublishing {}

fn publish_two_a_frame(world: &mut World) {
    if world.get_resource::<StopPublishing>().is_some() {
        return;
    }
    let mut values = world.resource_mut::<LaunchValues>();
    values.publish("game.b", "1").unwrap();
    values.publish("game.a", "1").unwrap();
}

#[test]
fn a_world_without_launch_values_published_none() {
    assert!(super::take_published(&mut World::default()).is_empty());
}
