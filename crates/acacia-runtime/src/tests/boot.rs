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
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("runtime.bin"),
        crate::project_boot::encode_runtime_manifest_with_packages(FIXTURE_PACKAGES),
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
    let published = LaunchValuesState::of_mut(app.world.resource_mut::<LaunchValues>()).drain_published();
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
                let values = world.resource_mut::<LaunchValues>();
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
            let values = app.world.resource_mut::<LaunchValues>();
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
