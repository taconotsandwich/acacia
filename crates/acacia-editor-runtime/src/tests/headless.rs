//! A client whose launch values say `instance.view` is `headless` runs as a
//! packaged headless player does: on the player's own assembly, with no
//! picture, no audio output and no device a package would open to be read.

use acacia_core::engine::{ToGlam, ToScript};
use std::cell::RefCell;

use acacia_ecs::{Phase, Resource, World};
use acacia_editor_play::{PlayLaunchValue, PlayStepResult};
use acacia_inspection::InspectionRequest;

use crate::presenter;
use crate::session_extension::PlaySessionExtension;
use crate::test_support::present_target;

use super::server_role::{project_with, started, window_resources};
use super::*;

thread_local! {
    /// Whether each session this thread built installed its packages for
    /// scripts, which is when a package opens a device for them to read.
    static INSTALLS: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
}

struct InstallLog;

const INSTALL_LOG: &'static dyn PlaySessionExtension = &InstallLog;

impl PlaySessionExtension for InstallLog {
    fn install(&self, _app: &mut App, scripts: bool) {
        INSTALLS.with_borrow_mut(|installs| installs.push(scripts));
    }
}

pub(super) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(INSTALL_LOG);
}

fn view(value: &str) -> [PlayLaunchValue; 1] {
    [PlayLaunchValue::new("instance.view", value)]
}

/// Enter `world` as a game whose `instance.view` is `value`.
fn enter_view(
    backend: &mut RuntimePlayBackend,
    world: &NodeFile,
    project: &Path,
    value: &str,
) -> Result<PlayStepResult, PlayError> {
    backend.enter(PlaySessionStart {
        launch_values: &view(value),
        ..PlaySessionStart::new(world, project)
    })
}

/// Whether `world` holds the kind of device `open` opens. The renderer's is a
/// type only its test support names here.
fn holds_what_opens<Device: Resource>(world: &World, _open: fn() -> Option<Device>) -> bool {
    world.get_resource::<Device>().is_some()
}

/// Lower every node by one.
fn sink(world: &mut World) {
    let nodes: Vec<_> = world.entities().collect();
    for node in nodes {
        if let Some(mut transform) = world.get_component_mut::<Transform3D>(node) {
            let position = transform.local_position();
            transform.set_local_position((position.to_glam() - glam::Vec3::Y).to_script());
        }
    }
}

/// The project enables every package a client opens a device for, and this
/// test links the graphics and input ones. A session of it that has a view is
/// refused here, for want of a presenter to open the graphics device.
#[test]
fn a_headless_session_opens_nothing_and_its_game_advances() {
    const PACKAGES: &[&str] = &[
        "acacia-audio",
        "acacia-input",
        "acacia-rendering",
        "acacia-ui",
        "acacia-window",
    ];
    let project = project_with(PACKAGES);
    let world = node_world_at(10.0);
    let mut backend = RuntimePlayBackend::new(PACKAGES);
    backend
        .set_controlled_clock(ControlledClock {
            frame_delta: 0.02,
            fixed_delta: Some(0.01),
        })
        .unwrap();
    let error = enter_view(&mut backend, &world, project.path(), "window").unwrap_err();
    assert!(error.to_string().contains("links no presenter"), "{error}");

    let launch_values = view("headless");
    let start = PlaySessionStart {
        launch_values: &launch_values,
        ..PlaySessionStart::new(&world, project.path())
    };
    backend
        .enter_with(start, |app| {
            app.add_exclusive_system(Phase::FixedUpdate, sink);
            Ok(())
        })
        .unwrap();

    assert_eq!(started(project.path()), [""; 0], "a package start opens the output");
    assert_eq!(backend.step(2).unwrap().frame, 2);
    assert_eq!(
        node_y(&backend.snapshot().unwrap()),
        6.0,
        "two fixed steps in each of two frames"
    );
    let session = backend.inspection_session().unwrap();
    let profiled = backend
        .inspect(InspectionRequest {
            session,
            domain: acacia_inspection::profiler_provider::PROFILER_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        })
        .unwrap();
    assert_eq!(profiled.records.len(), 1, "the profiler serves a headless game");
    assert!(!holds_what_opens(
        backend.play_session().unwrap().world(),
        acacia_gpu_test_support::linked_gpu
    ));
    backend.exit().unwrap();
}

/// A session without a Game View whose view is not `headless` starts the
/// project's packages and says what its cameras show.
#[test]
fn a_session_with_no_game_view_that_is_not_headless_starts_its_packages() {
    let world = node_world_at(1.0);
    for value in ["", "window"] {
        let project = project_with(&["acacia-audio"]);
        let mut backend = RuntimePlayBackend::new(&["acacia-audio"]);
        enter_view(&mut backend, &world, project.path(), value).unwrap();
        assert_eq!(started(project.path()), ["acacia-audio"], "{value:?}");
        assert!(backend.camera_status().is_some(), "{value:?}");
        backend.exit().unwrap();
    }
}

/// Input opens the gamepads for scripts that read it in a project without the
/// input package. A headless player of that project opens none.
#[test]
fn a_headless_session_installs_no_package_for_its_scripts() {
    let project = project_with(&[]);
    write_unbuilt_script_plugin(project.path());
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\" }\n",
    );
    let mut backend = RuntimePlayBackend::new(&[]);
    INSTALLS.take();
    for (value, installs) in [("window", [true]), ("headless", [false])] {
        let error = enter_view(&mut backend, &two_root_world(), project.path(), value).unwrap_err();
        assert!(error.to_string().contains("ghost"), "{error}");
        assert_eq!(INSTALLS.take(), installs, "{value}");
    }

    let project = no_package_project();
    for (managed, installs) in [(false, &[][..]), (true, &[false])] {
        let mut app = App::new();
        presenter::build_headless_app(&mut app, project.path(), managed, &[]).unwrap();
        assert_eq!(INSTALLS.take(), installs, "managed: {managed}");
        app.shutdown().unwrap();
    }
}

#[test]
fn a_headless_session_refuses_by_name_a_package_its_host_does_not_link() {
    let project = project_with(&["acacia-audio", "acacia-networking"]);
    let world = node_world_at(1.0);
    let mut backend = RuntimePlayBackend::new(&["acacia-audio"]);

    let error = enter_view(&mut backend, &world, project.path(), "headless").unwrap_err();

    assert!(
        error
            .to_string()
            .contains("engine package `acacia-networking` is not linked into this Play host"),
        "{error}"
    );
    assert!(!backend.is_active());
}

/// The game reads the window its own settings ask for, as in a packaged
/// headless player, and not the size of an editor's Game View.
#[cfg(feature = "presentation")]
#[test]
fn a_headless_game_sees_the_window_its_project_asks_for() {
    let project_enabling = |packages: &[&str]| {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(project.path(), packages, "[project]\n");
        write_test_setting(
            project.path(),
            "settings/player/player.acaciadata",
            "default_width = 1280\ndefault_height = 720\n",
        );
        project
    };
    let world = node_world_at(1.0);
    let game_view = PlayViewport {
        width: 640,
        height: 360,
        scale_factor: 2.0,
        focused: false,
    };
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.set_viewport(game_view).unwrap();
    let seen = |backend: &RuntimePlayBackend| {
        let state = backend
            .play_session()
            .unwrap()
            .world()
            .resource::<acacia_window::WindowState>();
        (
            state.title.clone(),
            state.width,
            state.height,
            state.scale_factor,
            state.focused,
        )
    };

    let headless = project_enabling(&["acacia-window"]);
    enter_view(&mut backend, &world, headless.path(), "headless").unwrap();
    let asked_for = ("test-project".to_owned(), 1280, 720, 1.0, true);
    assert_eq!(seen(&backend), asked_for);
    backend.set_viewport(game_view).unwrap();
    backend.step(1).unwrap();
    assert_eq!(seen(&backend), asked_for);
    backend.exit().unwrap();

    // A client with a view has a window without the package too.
    let viewed = project_enabling(&[]);
    enter_view(&mut backend, &world, viewed.path(), "window").unwrap();
    assert_eq!(seen(&backend), ("test-project".to_owned(), 640, 360, 2.0, false));
    backend.exit().unwrap();
}

/// As in the player, whose window is a package of the project.
#[test]
fn a_headless_game_of_a_project_without_a_window_sees_none() {
    let project = no_package_project();
    let mut backend = RuntimePlayBackend::new(&[]);
    enter_view(&mut backend, &node_world_at(1.0), project.path(), "headless").unwrap();
    backend.step(1).unwrap();
    assert_eq!(window_resources(backend.play_session().unwrap().world()), [""; 0]);
    backend.exit().unwrap();
}

#[test]
fn a_headless_session_says_it_has_no_picture_when_asked_for_a_frame() {
    let project = no_package_project();
    let world = node_world_at(1.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    enter_view(&mut backend, &world, project.path(), "headless").unwrap();
    let output = project.path().join("frame.png");
    let (_ring, target) = present_target(project.path(), 1, 320, 180, 1.0);

    for error in [
        backend
            .render_frame(&world, project.path(), 32, 32, &output)
            .unwrap_err(),
        backend.set_present(target).unwrap_err(),
    ] {
        assert!(error.to_string().contains("this game has no picture"), "{error}");
        assert!(error.to_string().contains("`instance.view` is `headless`"), "{error}");
    }

    assert!(!output.exists());
    assert_eq!(backend.camera_status(), None);
    assert_eq!(
        backend.step(1).unwrap().frame,
        1,
        "the game plays on without its picture"
    );
    backend.exit().unwrap();

    enter_view(&mut backend, &world, project.path(), "window").unwrap();
    assert!(backend.camera_status().is_some(), "the next game has a picture");
    backend.exit().unwrap();
}

#[test]
fn a_view_that_is_none_refuses_the_start_in_the_players_words() {
    let project = no_package_project();
    let world = node_world_at(1.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    for value in ["offscreen", "Headless"] {
        let error = enter_view(&mut backend, &world, project.path(), value).unwrap_err();
        assert_eq!(
            error.to_string(),
            PlayError::backend("instance.view: must be `window` or `headless`").to_string()
        );
        assert!(!backend.is_active());
    }
    enter_view(&mut backend, &world, project.path(), " headless ").unwrap();
    backend.exit().unwrap();
}

/// A host gives every server the `headless` view, and a server reads none: it
/// starts its own packages and holds no window whatever the value says.
#[test]
fn a_server_keeps_its_own_path_whatever_view_its_values_name() {
    for value in ["headless", "window", "offscreen"] {
        let project = project_with(&["acacia-http-server", "acacia-audio", "acacia-window"]);
        let mut server = RuntimePlayBackend::new_server(&["acacia-core", "acacia-http-server"]);
        enter_view(&mut server, &node_world_at(1.0), project.path(), value).unwrap();
        assert_eq!(started(project.path()), ["acacia-http-server"], "{value}");
        server.step(1).unwrap();
        assert_eq!(
            window_resources(server.play_session().unwrap().world()),
            [""; 0],
            "{value}"
        );
        server.exit().unwrap();
    }
}
