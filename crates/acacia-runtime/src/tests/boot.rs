use acacia_app::engine::{LaunchKey, LaunchValuesState};

use super::*;

#[test]
fn explicit_missing_and_relative_data_paths_fail_before_preparation() {
    let directory = tempfile::tempdir().unwrap();
    for path in [PathBuf::from("relative/data"), directory.path().join("missing")] {
        let mut prepared = false;
        let result = build_app(AppBoot::at(&path).prepare(|_, _| {
            prepared = true;
            Ok(())
        }));
        let error = result.err().expect("invalid data must fail startup");
        assert!(
            error
                .to_string()
                .contains("application data directory must be absolute")
                || error.to_string().contains("runtime data directory is incomplete")
        );
        assert!(!prepared);
    }
}

/// Engine packages the boot needs before scripts are wired. Every native
/// script fixture linked into this binary is wired, and the physics one
/// declares access to `Rigidbody3D`, which only the physics package registers.
#[cfg(not(feature = "native-plugin-embedded"))]
const FIXTURE_PACKAGES: &[&str] = if cfg!(all(feature = "scripting-rs", feature = "acacia-physics3d")) {
    &["acacia-physics3d"]
} else {
    &[]
};

#[cfg(not(feature = "native-plugin-embedded"))]
fn fixture() -> tempfile::TempDir {
    fixture_with_packages(&[])
}

/// A build with `packages` beside those the boot needs.
#[cfg(not(feature = "native-plugin-embedded"))]
fn fixture_with_packages(packages: &[&str]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("runtime.bin"),
        crate::project_boot::encode_runtime_manifest_with_packages(&[FIXTURE_PACKAGES, packages].concat()),
    )
    .unwrap();
    std::fs::write(
        directory.path().join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    directory
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn production_boot_prepares_and_shuts_down_application_services() {
    let directory = fixture();
    let prepared = std::rc::Rc::new(std::cell::Cell::new(false));
    let preparation = std::rc::Rc::clone(&prepared);
    let shutdowns = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let cleanup = std::sync::Arc::clone(&shutdowns);
    let mut app = build_app(AppBoot::at(directory.path()).prepare(|app, info| {
        assert_eq!(info.data_dir, directory.path());
        assert!(app.world.get_resource::<acacia_loader::AssetServer>().is_some());
        preparation.set(true);
        app.add_shutdown_hook("application-service", move |_| {
            cleanup.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
        Ok(())
    }))
    .unwrap();
    assert!(prepared.get());
    assert_eq!(shutdowns.load(std::sync::atomic::Ordering::SeqCst), 0);
    app.shutdown().unwrap();
    assert_eq!(shutdowns.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn failed_preparation_cleans_up_registered_services() {
    #[derive(Debug, PartialEq, Eq, thiserror::Error)]
    #[error("service setup failed")]
    struct SetupFailed;

    #[derive(Debug, PartialEq, Eq, thiserror::Error)]
    #[error("cleanup failed")]
    struct CleanupFailed;

    let directory = fixture();
    let shutdowns = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let cleanup = std::sync::Arc::clone(&shutdowns);
    let result = build_app(AppBoot::at(directory.path()).prepare(|app, _| {
        app.add_shutdown_hook("application-service", move |_| {
            cleanup.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(Box::new(CleanupFailed))
        });
        Err(Box::new(SetupFailed))
    }));
    let error = result.err().expect("preparation must fail startup");
    assert_eq!(
        std::error::Error::source(&error)
            .and_then(std::error::Error::source)
            .and_then(|source| source.downcast_ref::<SetupFailed>()),
        Some(&SetupFailed)
    );
    match error {
        AppPreparationError::StartupAndShutdown { startup, shutdown } => {
            assert_eq!(
                std::error::Error::source(&startup).and_then(|source| source.downcast_ref::<SetupFailed>()),
                Some(&SetupFailed)
            );
            assert!(matches!(
                shutdown.failures(),
                [hook]
                    if hook.name() == "application-service"
                        && hook.kind() == acacia_app::ShutdownHookFailureKind::Error
                        && std::error::Error::source(hook)
                            .and_then(|source| source.downcast_ref::<CleanupFailed>())
                            == Some(&CleanupFailed)
            ));
        }
        other => panic!("expected combined startup/shutdown failure, got {other}"),
    }
    assert_eq!(shutdowns.load(std::sync::atomic::Ordering::SeqCst), 1);
}

fn launch_values(pairs: &[(&str, &str)]) -> LaunchValues {
    let mut values = LaunchValues::default();
    for (key, value) in pairs {
        LaunchValuesState::of_mut(&mut values).set(LaunchKey::new(key).unwrap(), *value);
    }
    values
}

/// This boot stops before it builds a plugin, and the world has the values.
#[test]
fn launch_values_are_in_the_world_before_any_plugin_builds() {
    let boot = AppBoot::at("relative/data").launch_values(launch_values(&[("test.mode", "fast")]));
    let mut app = assemble_app(
        App::new(),
        boot,
        #[cfg(feature = "project-tests")]
        None,
    );
    assert!(app.world.get_resource::<acacia_app::Time>().is_none());
    assert_eq!(app.world.resource::<LaunchValues>().get("test.mode"), Some("fast"));
    app.shutdown().unwrap();
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn data_dir_directs_the_discovery_from_the_environment_or_an_argument() {
    let directory = fixture();
    let path = directory.path().to_str().unwrap();
    let missing = directory.path().join("missing");
    let from_env = crate::launch_values([("ACACIA_DATA_DIR".into(), path.into())], []).unwrap();
    let from_argument = crate::launch_values(
        [("ACACIA_DATA_DIR".into(), missing.clone().into())],
        ["game".into(), "--set".into(), format!("data.dir={path}").into()],
    )
    .unwrap();
    for values in [from_env, from_argument] {
        let mut found = None;
        let mut app = build_app(AppBoot::default().launch_values(values).prepare(|app, info| {
            assert_eq!(app.world.resource::<LaunchValues>().get("data.dir"), Some(path));
            found = Some(info.data_dir.clone());
            Ok(())
        }))
        .unwrap();
        app.shutdown().unwrap();
        assert_eq!(found.as_deref(), Some(directory.path()));
    }

    let explicit = launch_values(&[("data.dir", missing.to_str().unwrap())]);
    let mut app = build_app(AppBoot::at(directory.path()).launch_values(explicit)).unwrap();
    app.shutdown().unwrap();
}

/// The test binary has no data beside it, so discovery finds none.
#[test]
fn a_missing_or_blank_data_dir_falls_through_to_discovery() {
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing");
    for value in [missing.to_str().unwrap(), " ", ""] {
        let error = build_app(AppBoot::default().launch_values(launch_values(&[("data.dir", value)])))
            .err()
            .expect("no data must fail startup");
        assert!(
            error.to_string().contains("runtime data directory not found"),
            "{value:?}: {error}"
        );
    }
}

/// What a service the boot prepares reads of `net.listen`.
#[cfg(not(feature = "native-plugin-embedded"))]
fn prepared_listen(data_dir: &std::path::Path, values: LaunchValues) -> Option<String> {
    let mut read = None;
    let mut app = build_app(AppBoot::at(data_dir).launch_values(values).prepare(|app, _| {
        read = app
            .world
            .resource::<LaunchValues>()
            .get("net.listen")
            .map(str::to_owned);
        Ok(())
    }))
    .unwrap();
    app.shutdown().unwrap();
    read
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn the_launch_values_of_a_build_are_under_those_of_the_process() {
    let directory = fixture();
    crate::project_boot::pack_launch_values(directory.path(), &[("net.listen", "packed")]);
    for (pairs, read) in [
        (&[][..], "packed"),
        (&[("net.listen", "set")], "set"),
        (&[("net.listen", "")], ""),
    ] {
        assert_eq!(
            prepared_listen(directory.path(), launch_values(pairs)).as_deref(),
            Some(read)
        );
    }
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn a_packed_launch_key_that_is_none_stops_the_start() {
    let directory = fixture();
    crate::project_boot::pack_launch_values(directory.path(), &[("port", "s3cret-value")]);
    let mut prepared = false;
    let error = build_app(AppBoot::at(directory.path()).prepare(|_, _| {
        prepared = true;
        Ok(())
    }))
    .err()
    .expect("a bad packed launch key must stop the start");
    let AppPreparationError::Startup(startup) = error else {
        panic!("only the start must fail, got {error}");
    };
    let [message] = startup.errors() else {
        panic!("one error is expected, got {:?}", startup.errors());
    };
    let start = format!("failed to load runtime metadata from {}: ", directory.path().display());
    assert!(message.starts_with(&start), "{message}");
    assert!(message.contains("launch key \"port\" is not valid"), "{message}");
    assert!(!message.contains("s3cret-value"), "{message}");
    assert!(!prepared);
}

/// The root node of the world the build names.
#[cfg(not(feature = "native-plugin-embedded"))]
const HOME_ROOT: uuid::Uuid = uuid::Uuid::from_u128(0x10);
/// The root node of another world the build packed.
#[cfg(not(feature = "native-plugin-embedded"))]
const ARENA_ROOT: uuid::Uuid = uuid::Uuid::from_u128(0x20);

#[cfg(not(feature = "native-plugin-embedded"))]
fn pack_world(data_dir: &std::path::Path, packed: &str, root: uuid::Uuid) {
    let source = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "world"
format_version = {}

[[node]]
id = "{root}"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#,
        acacia_node::NODE_FILE_FORMAT
    );
    let node_file = acacia_node::parse_node_file(&source).unwrap();
    let path = data_dir.join(packed);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, acacia_node::binary::write::write_binary(&node_file).unwrap()).unwrap();
}

/// A build that starts in `home` and also packed `levels/arena`.
#[cfg(not(feature = "native-plugin-embedded"))]
fn fixture_with_worlds() -> tempfile::TempDir {
    let directory = fixture();
    let manifest_path = directory.path().join("runtime.bin");
    let mut manifest = acacia_loader::binary_manifest::from_bytes(&std::fs::read(&manifest_path).unwrap()).unwrap();
    manifest.startup_world = Some("assets/worlds/home.acacia".into());
    manifest.startup_node_bin = Some("worlds/home.bin".into());
    std::fs::write(
        &manifest_path,
        acacia_loader::binary_manifest::encode(&manifest).unwrap(),
    )
    .unwrap();
    pack_world(directory.path(), "worlds/home.bin", HOME_ROOT);
    pack_world(directory.path(), "worlds/levels/arena.bin", ARENA_ROOT);
    directory
}

/// The root of the world `values` starts in, and the source and the packed
/// path the boot tells its services.
#[cfg(not(feature = "native-plugin-embedded"))]
fn started_world(data_dir: &std::path::Path, values: LaunchValues) -> (uuid::Uuid, Option<String>, Option<String>) {
    let mut told = None;
    let mut app = build_app(AppBoot::at(data_dir).launch_values(values).prepare(|app, info| {
        let loaded = [HOME_ROOT, ARENA_ROOT]
            .into_iter()
            .filter(|root| app.world.lookup_by_id(*root).is_some())
            .collect::<Vec<_>>();
        let [root] = loaded[..] else {
            panic!("one world must load, found the roots {loaded:?}");
        };
        told = Some((root, info.startup_world.clone(), info.startup_node_bin.clone()));
        Ok(())
    }))
    .unwrap();
    app.shutdown().unwrap();
    told.unwrap()
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn the_world_a_launch_names_replaces_the_builds_for_every_service() {
    let directory = fixture_with_worlds();
    let arena = (
        ARENA_ROOT,
        Some("assets/worlds/levels/arena.acacia".to_owned()),
        Some("worlds/levels/arena.bin".to_owned()),
    );
    let from_env = crate::launch_values(
        [(
            "ACACIA_WORLD_STARTUP".into(),
            "assets/worlds/levels/arena.acacia".into(),
        )],
        [],
    )
    .unwrap();
    assert_eq!(started_world(directory.path(), from_env), arena);
    let respelled = launch_values(&[("world.startup", r" ./assets\worlds\levels\arena.acacia ")]);
    assert_eq!(started_world(directory.path(), respelled), arena);
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn an_unset_or_blank_startup_world_leaves_the_builds() {
    let directory = fixture_with_worlds();
    let home = (
        HOME_ROOT,
        Some("assets/worlds/home.acacia".to_owned()),
        Some("worlds/home.bin".to_owned()),
    );
    for values in [
        LaunchValues::default(),
        launch_values(&[("world.startup", "")]),
        launch_values(&[("world.startup", "  ")]),
    ] {
        assert_eq!(started_world(directory.path(), values), home);
    }
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn a_startup_world_the_build_cannot_load_stops_the_start() {
    let directory = fixture_with_worlds();
    std::fs::create_dir(directory.path().join("worlds/folder.bin")).unwrap();
    let missing = "only worlds under assets/worlds/ are packed";
    for (path, reason) in [
        (
            "/assets/worlds/home.acacia",
            "'/assets/worlds/home.acacia' must be relative to the project".to_owned(),
        ),
        (
            "assets/../worlds/home.acacia",
            "'assets/../worlds/home.acacia' must stay inside the project".to_owned(),
        ),
        (
            "worlds/home.acacia",
            "'worlds/home.acacia' must be under assets/".to_owned(),
        ),
        (
            "assets/worlds/home.bin",
            "'assets/worlds/home.bin' must name a .acacia file".to_owned(),
        ),
        (
            "assets/scenes/cave.acacia",
            format!("this build has no world 'assets/scenes/cave.acacia'; {missing}"),
        ),
        (
            "assets/worlds/folder.acacia",
            format!("this build has no world 'assets/worlds/folder.acacia'; {missing}"),
        ),
    ] {
        let mut prepared = false;
        let boot = AppBoot::at(directory.path())
            .launch_values(launch_values(&[("world.startup", path)]))
            .prepare(|_, _| {
                prepared = true;
                Ok(())
            });
        let error = build_app(boot).err().expect("a bad startup world must stop the start");
        let AppPreparationError::Startup(startup) = error else {
            panic!("only the start must fail, got {error}");
        };
        assert_eq!(startup.errors(), [format!("world.startup: {reason}")]);
        assert!(!prepared);
    }
}

#[cfg(all(feature = "project-tests", not(feature = "native-plugin-embedded")))]
#[test]
fn a_test_session_leaves_published_values_in_the_world() {
    let directory = fixture();
    let user = tempfile::tempdir().unwrap();
    let mut app = build_test_app(
        None,
        launch_values(&[("data.dir", directory.path().to_str().unwrap())]),
        crate::TestAppOptions {
            mode: crate::TestAppMode::Run,
            software_adapter: None,
            user_root: user.path().to_owned(),
        },
        |app, info| {
            assert_eq!(info.data_dir, directory.path());
            app.world
                .resource_mut::<LaunchValues>()
                .publish("test.first", "1")
                .unwrap();
            app.add_shutdown_hook("publishes", |world| {
                world.resource_mut::<LaunchValues>().publish("test.last", "2")?;
                Ok(())
            });
            Ok(())
        },
    )
    .unwrap();
    app.run_once();
    app.update();
    app.shutdown().unwrap();
    let mut launch_values = app.world.resource_mut::<LaunchValues>();
    let published = LaunchValuesState::of_mut(&mut launch_values).drain_published();
    assert_eq!(
        published.map(|value| value.to_string()).collect::<Vec<_>>(),
        ["acacia:published test.first=1", "acacia:published test.last=2"]
    );
}

/// Set in a rerun of this test binary that plays the packed project.
#[cfg(not(feature = "native-plugin-embedded"))]
const PLAYER_PROCESS: &str = "ACACIA_TEST_PLAYER_PROCESS";

/// The command that runs `test` of this binary again as a player process. That
/// test looks for [`PLAYER_PROCESS`] first.
#[cfg(not(feature = "native-plugin-embedded"))]
fn player_process(test: &str, data_dir: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", &format!("boot::native::tests::{test}"), "--nocapture"])
        .env(PLAYER_PROCESS, "1")
        .env("ACACIA_DATA_DIR", data_dir)
        .env("ACACIA_TEST_LISTEN", "127.0.0.1:4000")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    command
}

/// Play as an entry point does, on this process's own environment and
/// arguments, and publish the address the environment asked for. One more
/// value is published as the app shuts down, once standard input is closed.
#[cfg(not(feature = "native-plugin-embedded"))]
fn play_and_exit() {
    if std::env::var_os(PLAYER_PROCESS).is_none() {
        return;
    }
    // The test harness has begun a line of its own.
    println!();
    let values = crate::launch_values(std::env::vars_os(), std::env::args_os()).unwrap();
    let boot = AppBoot::default().launch_values(values).prepare(|app, _| {
        let mut frame = 0;
        app.add_exclusive_system(acacia_ecs::Phase::Update, move |world: &mut acacia_ecs::World| {
            frame += 1;
            if frame == 1 {
                let mut values = world.resource_mut::<LaunchValues>();
                let address = values.get("test.listen").unwrap().to_owned();
                values.publish("test.bound", address).unwrap();
                values.publish("test.another", "5000").unwrap();
            }
            if frame == 3 {
                world.resource::<acacia_app::AppExit>().request();
            }
        });
        app.add_shutdown_hook("publishes-last", |world| {
            std::io::copy(&mut std::io::stdin(), &mut std::io::sink())?;
            world.resource_mut::<LaunchValues>().publish("test.last", "6000")?;
            Ok(())
        });
        Ok(())
    });
    #[cfg(feature = "server")]
    let code = crate::run_server(boot).unwrap();
    #[cfg(not(feature = "server"))]
    let code = crate::run_headless_once(boot).unwrap();
    std::process::exit(code);
}

/// A windowed game skips rendering while its window is hidden, and its frames
/// still end.
#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn a_value_is_printed_as_its_frame_ends_and_as_the_app_shuts_down() {
    if std::env::var_os(PLAYER_PROCESS).is_some() {
        // The test harness has begun a line of its own.
        println!();
        let values = crate::launch_values(std::env::vars_os(), std::env::args_os()).unwrap();
        let mut app = build_app(AppBoot::default().launch_values(values)).unwrap();
        let publish = |app: &mut App, value: &str| {
            let mut values = app.world.resource_mut::<LaunchValues>();
            values.publish("test.bound", value).unwrap();
        };
        publish(&mut app, "1");
        app.run_once();
        println!("rendered");
        publish(&mut app, "2");
        app.run_frame(acacia_app::FrameExecution::UpdateOnly);
        println!("updated");
        app.end_unrendered_frame();
        println!("ended");
        app.update();
        println!("idle");
        publish(&mut app, "3");
        app.shutdown().unwrap();
        println!("stopped");
        return;
    }
    let directory = fixture();
    let output = player_process(
        "a_value_is_printed_as_its_frame_ends_and_as_the_app_shuts_down",
        directory.path(),
    )
    .output()
    .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = [
        "acacia:published test.bound=1",
        "rendered",
        "updated",
        "acacia:published test.bound=2",
        "ended",
        "idle",
        "acacia:published test.bound=3",
        "stopped",
    ];
    assert!(
        stdout.contains(&format!("\n{}\n", expected.join("\n"))),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn a_process_prints_each_published_value_once_and_in_order() {
    play_and_exit();
    let directory = fixture();
    let output = player_process(
        "a_process_prints_each_published_value_once_and_in_order",
        directory.path(),
    )
    .output()
    .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    let published: Vec<&str> = stdout
        .lines()
        .filter(|line| line.contains("acacia:published"))
        .collect();
    assert_eq!(
        published,
        [
            "acacia:published test.bound=127.0.0.1:4000",
            "acacia:published test.another=5000",
            "acacia:published test.last=6000",
        ],
        "{stdout}{stderr}"
    );
}

/// A supervisor may stop reading the output of a process that runs on.
#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn a_process_survives_a_closed_standard_output() {
    use std::io::BufRead;

    play_and_exit();
    let directory = fixture();
    let mut child = player_process("a_process_survives_a_closed_standard_output", directory.path())
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(stdout.any(|line| line.unwrap() == "acacia:published test.another=5000"));
    drop(stdout);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// The C entry point an embedding host calls, with nothing but the process to
/// find the project by.
#[cfg(not(feature = "native-plugin-embedded"))]
#[test]
fn the_c_entry_point_boots_with_the_launch_values_of_its_process() {
    const TEST: &str = "the_c_entry_point_boots_with_the_launch_values_of_its_process";
    if std::env::var_os(PLAYER_PROCESS).is_some() {
        println!("\nentry returned {}", crate::acacia_runtime_entry());
        return;
    }
    let directory = fixture();
    let missing = directory.path().join("missing");
    for (data_dir, code) in [(directory.path(), 0), (missing.as_path(), -1)] {
        let output = player_process(TEST, data_dir).output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(&format!("\nentry returned {code}\n")), "{stdout}");
    }
}

#[cfg(not(any(feature = "server", feature = "native-plugin-embedded")))]
#[test]
fn a_view_that_is_neither_of_the_two_stops_the_start() {
    let directory = fixture();
    let mut prepared = false;
    let boot = AppBoot::at(directory.path())
        .launch_values(launch_values(&[("instance.view", "s3cret-view")]))
        .prepare(|_, _| {
            prepared = true;
            Ok(())
        });
    let error = build_app(boot).err().expect("a bad view must stop the start");
    let AppPreparationError::Startup(startup) = error else {
        panic!("only the start must fail, got {error}");
    };
    assert_eq!(startup.errors(), ["instance.view: must be `window` or `headless`"]);
    assert!(!prepared);
}

/// A plan gives every instance its view, a server among them.
#[cfg(all(feature = "server", not(feature = "native-plugin-embedded")))]
#[test]
fn a_server_starts_whatever_its_view_is() {
    let directory = fixture();
    for view in ["headless", "window", "other"] {
        let boot = AppBoot::at(directory.path()).launch_values(launch_values(&[("instance.view", view)]));
        build_app(boot).unwrap().shutdown().unwrap();
    }
}

#[cfg(all(
    feature = "acacia-window",
    not(any(feature = "server", feature = "native-plugin-embedded"))
))]
#[test]
fn a_headless_client_reports_the_window_of_its_project_and_opens_none() {
    let directory = fixture_with_packages(&["acacia-window"]);
    let settings = acacia_app::SettingsScope::Player
        .directory(directory.path(), None)
        .unwrap();
    std::fs::create_dir_all(&settings).unwrap();
    let size = acacia_binary::Table::from([
        ("default_width".to_owned(), acacia_binary::Value::Integer(1280)),
        ("default_height".to_owned(), acacia_binary::Value::Integer(720)),
    ]);
    std::fs::write(
        settings.join("player.acaciadata"),
        acacia_binary::binary_value::encode_table(&size).unwrap(),
    )
    .unwrap();
    let boot = AppBoot::at(directory.path()).launch_values(launch_values(&[("instance.view", "headless")]));
    let mut app = build_app(boot).unwrap();
    app.run_once();
    assert!(app.world.get_resource::<acacia_window::NativeWindowHandles>().is_none());
    {
        let window = app.world.resource::<acacia_window::WindowState>();
        assert_eq!((window.width, window.height), (1280, 720));
        assert_eq!(window.scale_factor, 1.0);
        assert!(window.focused);
    }
    app.shutdown().unwrap();
}

/// Play as a client's entry point does, publish the first and the third frame,
/// and leave on the third with the code `test.leave` names, if any.
#[cfg(not(any(feature = "server", feature = "native-plugin-embedded")))]
fn play_client_and_exit() {
    if std::env::var_os(PLAYER_PROCESS).is_none() {
        return;
    }
    // The test harness has begun a line of its own.
    println!();
    let values = crate::launch_values(std::env::vars_os(), std::env::args_os()).unwrap();
    let boot = AppBoot::default().launch_values(values).prepare(|app, _| {
        let mut frame = 0;
        app.add_exclusive_system(acacia_ecs::Phase::Update, move |world: &mut acacia_ecs::World| {
            frame += 1;
            if frame != 1 && frame != 3 {
                return;
            }
            let mut values = world.resource_mut::<LaunchValues>();
            values.publish("test.frame", frame.to_string()).unwrap();
            let leave = values.get("test.leave").map(|code| code.parse().unwrap());
            if let (3, Some(code)) = (frame, leave) {
                world.resource::<acacia_app::AppExit>().request_with_code(code);
            }
        });
        app.add_shutdown_hook("publishes-last", |world| {
            world.resource_mut::<LaunchValues>().publish("test.last", "1")?;
            Ok(())
        });
        Ok(())
    });
    std::process::exit(crate::run_native(boot).unwrap());
}

/// [`player_process`] on a machine without a display.
#[cfg(not(any(feature = "server", feature = "native-plugin-embedded")))]
fn client_process(test: &str, data_dir: &std::path::Path) -> std::process::Command {
    let mut command = player_process(test, data_dir);
    for display in ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"] {
        command.env_remove(display);
    }
    command
}

#[cfg(all(unix, not(any(feature = "server", feature = "native-plugin-embedded"))))]
#[test]
fn a_headless_client_runs_without_a_display_until_it_is_told_to_stop() {
    use std::io::BufRead;

    play_client_and_exit();
    let directory = fixture();
    let mut child = client_process(
        "a_headless_client_runs_without_a_display_until_it_is_told_to_stop",
        directory.path(),
    )
    .env("ACACIA_INSTANCE_VIEW", "headless")
    .spawn()
    .unwrap();
    let mut lines = std::io::BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map(Result::unwrap);
    let running = lines.any(|line| line == "acacia:published test.frame=3");
    if running {
        let asked = std::process::Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(asked.success());
    }
    let shut_down = lines.any(|line| line == "acacia:published test.last=1");
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(running && shut_down, "{stderr}");
    assert_eq!(output.status.code(), Some(0), "{stderr}");
}

#[cfg(not(any(feature = "server", feature = "native-plugin-embedded")))]
#[test]
fn a_headless_client_ends_with_the_exit_code_of_its_game() {
    play_client_and_exit();
    let directory = fixture();
    let output = client_process(
        "a_headless_client_ends_with_the_exit_code_of_its_game",
        directory.path(),
    )
    .env("ACACIA_INSTANCE_VIEW", "headless")
    .env("ACACIA_TEST_LEAVE", "7")
    .output()
    .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(7), "{stderr}");
}

#[cfg(not(any(feature = "server", feature = "native-plugin-embedded", feature = "internal-window")))]
#[test]
fn a_client_without_a_window_backend_runs_one_frame() {
    play_client_and_exit();
    let directory = fixture();
    let output = client_process("a_client_without_a_window_backend_runs_one_frame", directory.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let published: Vec<&str> = stdout
        .lines()
        .filter(|line| line.contains("acacia:published"))
        .collect();
    assert_eq!(
        published,
        ["acacia:published test.frame=1", "acacia:published test.last=1"],
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0));
}

/// The gamepad library runs threads of its own name for as long as it is open.
#[cfg(all(
    target_os = "linux",
    feature = "acacia-input",
    feature = "gamepad",
    not(any(feature = "server", feature = "native-plugin-embedded"))
))]
#[test]
fn only_a_client_with_a_view_opens_the_gamepads() {
    const TEST: &str = "only_a_client_with_a_view_opens_the_gamepads";
    if std::env::var_os(PLAYER_PROCESS).is_some() {
        let values = crate::launch_values(std::env::vars_os(), std::env::args_os()).unwrap();
        let mut app = build_app(AppBoot::default().launch_values(values)).unwrap();
        let has_gamepads = || {
            std::fs::read_dir("/proc/self/task").unwrap().any(|task| {
                let name = task.unwrap().path().join("comm");
                std::fs::read_to_string(name).is_ok_and(|name| name.trim() == "gilrs")
            })
        };
        // A thread takes its name only once it runs.
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while !has_gamepads() && std::time::Instant::now() < limit {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        println!("\ngamepads: {}", has_gamepads());
        app.shutdown().unwrap();
        return;
    }
    let directory = fixture_with_packages(&["acacia-input"]);
    for (view, opened) in [("window", true), ("headless", false)] {
        let output = client_process(TEST, directory.path())
            .env("ACACIA_INSTANCE_VIEW", view)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("\ngamepads: {opened}\n")),
            "{view}: {stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
