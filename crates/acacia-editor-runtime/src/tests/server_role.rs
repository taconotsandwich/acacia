//! A host plays a game's client or its dedicated server. Each runs the packages
//! a build for its role has and reads the scripts built for it, and a server's
//! app holds nothing of a window, a graphics device or an input device.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use acacia_ecs::{Resource, World};
use acacia_engine_packages::engine_package_runs_in_role;

use crate::play_start::PlayStart;
use crate::presenter::PlayAdapter;
use crate::project_config;

use super::*;

/// The packages the fixtures below were started for, by project.
static STARTED: Mutex<Vec<(PathBuf, &str)>> = Mutex::new(Vec::new());

pub(super) fn started(project: &Path) -> Vec<&'static str> {
    STARTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(root, _)| root == project)
        .map(|(_, package)| *package)
        .collect()
}

fn record_start(project: &Path, package: &'static str) {
    STARTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((project.to_owned(), package));
}

pub(super) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PlayStart {
        package: "acacia-audio",
        start: |_, project| record_start(project, "acacia-audio"),
    });
    registry.add(PlayStart {
        package: "acacia-ui",
        start: |_, project| record_start(project, "acacia-ui"),
    });
    registry.add(PlayStart {
        package: "acacia-http-server",
        start: |_, project| record_start(project, "acacia-http-server"),
    });
}

pub(super) fn project_with(packages: &[&str]) -> tempfile::TempDir {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), packages, "");
    project
}

fn apply(packages: &[&str], role: RuntimeRole, linked: &'static [&'static str]) -> Result<App, PlayError> {
    let project = project_with(packages);
    let mut app = RuntimePlayBackend::build_scripting_app();
    let screen = RuntimePlayBackend::new(linked).game_screen();
    project_config::apply_engine_packages(&mut app, project.path(), screen, PlayAdapter::Project, role, linked)?;
    Ok(app)
}

fn refusal(packages: &[&str], role: RuntimeRole, linked: &'static [&'static str]) -> String {
    match apply(packages, role, linked) {
        Ok(_) => panic!("a {} host linking {linked:?} must refuse {packages:?}", role.as_str()),
        Err(error) => error.to_string(),
    }
}

/// A player's interface, window and renderer run in no server, and an HTTP
/// server runs in no player: neither has to be linked for the role that leaves
/// it out.
#[test]
fn a_host_skips_the_packages_only_the_other_role_runs() {
    for package in ["acacia-ui", "acacia-window", "acacia-rendering", "acacia-input"] {
        assert!(!engine_package_runs_in_role(package, true), "{package}");
    }
    assert!(!engine_package_runs_in_role("acacia-http-server", false));

    apply(&["acacia-ui", "acacia-audio"], RuntimeRole::Server, &["acacia-core"]).unwrap();
    apply(&["acacia-http-server"], RuntimeRole::Client, &[]).unwrap();
}

#[test]
fn a_server_refuses_by_name_a_package_it_runs_and_does_not_link() {
    let packages = ["acacia-networking", "acacia-http-server"];
    for (linked, missing) in [
        (&["acacia-core", "acacia-networking"][..], "acacia-http-server"),
        (&["acacia-core", "acacia-http-server"][..], "acacia-networking"),
        (&["acacia-http-server", "acacia-networking"][..], "acacia-core"),
    ] {
        let error = refusal(&packages, RuntimeRole::Server, linked);
        assert!(
            error.contains(&format!("engine package `{missing}` is not linked into this Play host")),
            "{error}"
        );
    }
    // `acacia-http`, which the server requires, has no runtime feature to link.
    apply(
        &packages,
        RuntimeRole::Server,
        &["acacia-core", "acacia-http-server", "acacia-networking"],
    )
    .unwrap();
}

/// A server image lists every package it runs, so one that another package
/// requires is checked as well.
#[test]
fn a_server_refuses_a_requirement_it_does_not_link() {
    let error = refusal(
        &["acacia-cloth"],
        RuntimeRole::Server,
        &["acacia-core", "acacia-cloth", "acacia-physics"],
    );
    assert!(error.contains("`acacia-physics3d`"), "{error}");
}

#[test]
fn a_client_refuses_by_name_a_package_both_roles_run() {
    let error = refusal(&["acacia-networking"], RuntimeRole::Client, &["acacia-http-server"]);
    assert!(error.contains("`acacia-networking`"), "{error}");
}

#[test]
fn a_presenting_player_runs_the_client_packages() {
    let project = project_with(&["acacia-http-server", "acacia-networking"]);
    assert_eq!(
        project_config::engine_packages(project.path(), RuntimeRole::Client).unwrap(),
        ["acacia-core", "acacia-http", "acacia-networking"]
    );
}

#[test]
fn a_session_starts_only_the_packages_of_its_role() {
    let packages = ["acacia-ui", "acacia-http-server"];
    for (role, expected) in [
        (RuntimeRole::Client, "acacia-ui"),
        (RuntimeRole::Server, "acacia-http-server"),
    ] {
        let project = project_with(&packages);
        let mut app = RuntimePlayBackend::build_app();
        project_config::start_packages(&mut app, project.path(), role).unwrap();
        assert_eq!(started(project.path()), [expected], "{}", role.as_str());
    }

    let project = project_with(&[]);
    let mut app = RuntimePlayBackend::build_app();
    project_config::start_packages(&mut app, project.path(), RuntimeRole::Server).unwrap();
    assert!(started(project.path()).is_empty());
}

/// Each role reads its own scripts, so the other role's build never stands in
/// for a missing one.
#[test]
fn missing_scripts_are_reported_for_the_role_and_its_folder() {
    type NewBackend = fn(&'static [&'static str]) -> RuntimePlayBackend;
    let client = acacia_paths::editor_scripts_native_dir as fn(&Path) -> PathBuf;
    let server = acacia_paths::editor_server_scripts_native_dir as fn(&Path) -> PathBuf;
    for (new_backend, role, own, other) in [
        (RuntimePlayBackend::new as NewBackend, "client", client, server),
        (RuntimePlayBackend::new_server as NewBackend, "server", server, client),
    ] {
        let project = project_with(&[]);
        let other = other(project.path());
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("Game.runtimeconfig.json"), "{}").unwrap();
        let own = own(project.path());

        let mut backend = new_backend(&[]);
        let error = backend
            .enter(PlaySessionStart::new(&authored_script_world(), project.path()))
            .expect_err("a scripted world must not enter without the scripts of its role")
            .to_string();
        assert!(
            error.contains(&format!(
                "compiled scripts are not available for the {role} at {};",
                own.display()
            )),
            "{error}"
        );

        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("Game.runtimeconfig.json"), "{}").unwrap();
        let error = backend
            .enter(PlaySessionStart::new(&authored_script_world(), project.path()))
            .expect_err("the scripts of the role carry no field map")
            .to_string();
        assert!(error.contains("missing script field map"), "{error}");
        assert!(error.contains(&own.display().to_string()), "{error}");
    }
}

/// A plugin that links the script API only under its `server` feature is a
/// script crate of the server and an extension of the client.
#[test]
fn a_native_plugin_is_resolved_with_the_features_of_the_role() {
    let project = project_with(&[]);
    let plugin = write_unbuilt_script_plugin(project.path()).join("Cargo.toml");
    let manifest = std::fs::read_to_string(&plugin).unwrap();
    let client_only = manifest.replace(", features = [\"script\"]", "");
    assert_ne!(client_only, manifest);
    std::fs::write(
        &plugin,
        format!("{client_only}[features]\nserver = [\"acacia/script\"]\n"),
    )
    .unwrap();
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\" }\n",
    );

    for (role, scripts) in [(RuntimeRole::Client, false), (RuntimeRole::Server, true)] {
        let plugins = project_config::resolve_native_plugins(project.path(), role).unwrap();
        assert_eq!(
            plugins.iter().map(|plugin| plugin.links_script_api).collect::<Vec<_>>(),
            [scripts],
            "{}",
            role.as_str()
        );
        assert!(RuntimePlayBackend::project_has_native_scripts(project.path(), role));
    }
}

/// The editor's attach list reads the client's folder, so a server's session
/// leaves that list as it is.
#[cfg(feature = "native-play")]
#[test]
fn a_session_publishes_its_rust_scripts_in_the_folder_of_its_role() {
    for (role, own, other) in [
        (RuntimeRole::Client, "scripts-native", "scripts-native-server"),
        (RuntimeRole::Server, "scripts-native-server", "scripts-native"),
    ] {
        let project = project_with(&["acacia-script-rs"]);
        let mut app = RuntimePlayBackend::build_scripting_app();
        RuntimePlayBackend::load_native_play_plugins(&mut app, project.path(), role).unwrap();
        let output = project.path().join("builds/editor/debug");
        assert!(
            output.join(own).join("native_behavior_manifest.json").is_file(),
            "{}",
            role.as_str()
        );
        assert!(!output.join(other).exists(), "{}", role.as_str());
    }
}

fn held<R: Resource>(world: &World) -> Option<&'static str> {
    world.resources().contains::<R>().then(std::any::type_name::<R>)
}

/// Every resource a windowed game keeps of its window, pointer and input.
pub(super) fn window_resources(world: &World) -> Vec<&'static str> {
    [
        held::<acacia_window::CurrentRenderWindow>(world),
        held::<acacia_window::NativeWindowHandles>(world),
        held::<acacia_window::PointerCapabilities>(world),
        held::<acacia_window::TextInputClaims>(world),
        held::<acacia_window::WindowAccessibility>(world),
        held::<acacia_window::WindowCloseRequests>(world),
        held::<acacia_window::WindowCommands>(world),
        held::<acacia_window::WindowEvents>(world),
        held::<acacia_window::WindowFileDialogs>(world),
        held::<acacia_window::WindowInputFrames>(world),
        held::<acacia_window::WindowMenus>(world),
        held::<acacia_window::WindowPreparation>(world),
        held::<acacia_window::WindowState>(world),
        held::<acacia_window::Windows>(world),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The systems of a frame that belong to a window, a graphics device, an audio
/// output or an input device, by the crate that defines them. The UI's script
/// bindings (`acacia_ui_ffi`) are none: any app of a build that links them
/// frees the handles of dropped listeners.
fn device_systems(backend: &mut RuntimePlayBackend) -> Vec<String> {
    let app = &mut backend.session.as_mut().unwrap().app;
    acacia_ecs::schedule::set_profiling_detail(acacia_ecs::schedule::ProfilingDetailLevel::Standard);
    acacia_ecs::schedule::enable_profiling(true);
    app.update();
    acacia_ecs::schedule::enable_profiling(false);
    let frame = acacia_ecs::schedule::take_frame_timings().expect("a profiled frame records its systems");
    assert!(!frame.system_timings.is_empty());
    frame
        .system_timings
        .into_iter()
        .map(|system| system.name)
        .filter(|name| {
            [
                "acacia_window",
                "acacia_winit",
                "acacia_rhi",
                "acacia_gpu",
                "acacia_render",
                "acacia_ui::",
                "acacia_input",
                "acacia_audio",
                "acacia_runtime::offscreen_screen",
            ]
            .iter()
            .any(|owner| name.contains(owner))
        })
        .collect()
}

/// The window, graphics and input crates are linked into this test, as they may
/// be into a server image. Linking them gives a server's app none of their
/// resources or systems, even for a project that enables their packages.
#[test]
fn a_server_session_has_no_window_graphics_audio_or_input() {
    let project = project_with(&[
        "acacia-audio",
        "acacia-http-server",
        "acacia-input",
        "acacia-networking",
        "acacia-rendering",
        "acacia-ui",
        "acacia-window",
    ]);
    let mut server = RuntimePlayBackend::new_server(&["acacia-core", "acacia-http-server", "acacia-networking"]);
    server
        .enter(PlaySessionStart::new(&node_world_at(1.0), project.path()))
        .unwrap();
    assert_eq!(window_resources(server.play_session().unwrap().world()), [""; 0]);
    assert_eq!(device_systems(&mut server), [""; 0]);

    server
        .set_viewport(PlayViewport {
            width: 640,
            height: 360,
            scale_factor: 2.0,
            focused: true,
        })
        .unwrap();
    server.step(1).unwrap();
    assert_eq!(window_resources(server.play_session().unwrap().world()), [""; 0]);
    assert_eq!(node_y(&server.snapshot().unwrap()), 1.0);
    server.exit().unwrap();
}

/// Input, audio and render settings, whose providers only packages register
/// that no server runs.
fn write_package_settings(project: &Path) {
    for file in ["input", "audio_mixer", "render_pipeline"] {
        write_test_setting(project, &format!("settings/project/{file}.acaciadata"), "");
    }
}

/// A project's settings files are there for all its games, so a server starts
/// beside the ones only its clients read, as a built server does.
#[test]
fn a_server_session_starts_beside_the_settings_only_clients_read() {
    let project = project_with(&["acacia-audio", "acacia-input", "acacia-rendering"]);
    write_package_settings(project.path());
    write_test_setting(
        project.path(),
        "settings/player/player.acaciadata",
        "target_frame_rate = 30\n",
    );
    let mut server = RuntimePlayBackend::new_server(&["acacia-core"]);
    server
        .enter(PlaySessionStart::new(&node_world_at(1.0), project.path()))
        .unwrap();
    assert_eq!(server.target_frame_rate(), Some(30));
    server.exit().unwrap();
}

/// The files of a package the project no longer enables stay behind, and a
/// built player leaves them out.
#[test]
fn a_session_of_either_role_starts_beside_the_settings_of_a_disabled_package() {
    let project = project_with(&[]);
    write_package_settings(project.path());
    for mut backend in [
        RuntimePlayBackend::new(&[]),
        RuntimePlayBackend::new_server(&["acacia-core"]),
    ] {
        backend
            .enter(PlaySessionStart::new(&node_world_at(1.0), project.path()))
            .unwrap();
        backend.exit().unwrap();
    }
}

/// A file no engine package knows may be one a project's own plugin registers
/// a provider for, so a session without the provider refuses it.
#[test]
fn a_session_of_either_role_refuses_settings_nothing_provides() {
    let project = project_with(&[]);
    write_test_setting(project.path(), "settings/project/unowned.acaciadata", "value = 1\n");
    for mut backend in [
        RuntimePlayBackend::new(&[]),
        RuntimePlayBackend::new_server(&["acacia-core"]),
    ] {
        let error = backend
            .enter(PlaySessionStart::new(&node_world_at(1.0), project.path()))
            .expect_err("settings without a provider refuse the start");
        let message = error.to_string();
        assert!(message.contains("unowned"), "got: {message}");
        assert!(message.contains("unowned.acaciadata"), "got: {message}");
        assert!(
            message.contains("no engine package and no script type reads it"),
            "got: {message}"
        );
    }
}

/// The same checks find the window of a client's session.
#[cfg(feature = "presentation")]
#[test]
fn a_client_session_has_the_game_view_as_its_window() {
    let project = no_package_project();
    let mut client = RuntimePlayBackend::new(&[]);
    client
        .enter(PlaySessionStart::new(&node_world_at(1.0), project.path()))
        .unwrap();
    let held = window_resources(client.play_session().unwrap().world());
    assert!(
        held.contains(&std::any::type_name::<acacia_window::WindowState>()),
        "{held:?}"
    );
    let systems = device_systems(&mut client);
    assert!(
        systems
            .iter()
            .any(|name| name.contains("acacia_runtime::offscreen_screen")),
        "{systems:?}"
    );
    client.exit().unwrap();
}
