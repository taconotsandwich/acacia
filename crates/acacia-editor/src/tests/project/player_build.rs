//! The player build spawns the `acacia` CLI that executable lookup resolves.
//!
//! The editor's own executable is `acacia-editor-app`; spawning it for a build
//! would relaunch the editor. These tests run the lookup for real: a child
//! process of the test binary runs with a `PATH` that holds only a recording
//! stand-in CLI, so the spawned executable shows in what the stand-in records.

use std::path::Path;
use std::process::{Command, Output};

use super::*;

const PROJECT_ENV: &str = "ACACIA_EDITOR_TEST_PLAYER_BUILD_PROJECT";
const RECORD_ENV: &str = "ACACIA_EDITOR_TEST_PLAYER_BUILD_RECORD";
const STAND_IN_OUTPUT: &str = "/stand-in/player";
const STAND_IN_EXECUTABLE: &str = "/stand-in/player/game";

/// Run this test's own binary again as the one test `test_name`, with `PATH`
/// naming only `path_dir`, so executable lookups in the child see nothing else.
fn run_test_with_path(test_name: &str, path_dir: &Path, envs: &[(&str, &Path)]) -> Output {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("PATH", path_dir);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().unwrap()
}

#[cfg(unix)]
fn write_recording_cli(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let report = format!(
        concat!(
            r#"{{"profile":"linux-dev","result":"Succeeded","outputPath":"{output}","#,
            r#""executablePath":"{executable}","durationMs":1.0,"warnings":[],"errors":[]}}"#
        ),
        output = STAND_IN_OUTPUT,
        executable = STAND_IN_EXECUTABLE,
    );
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"${RECORD_ENV}\"\necho '{report}'\n");
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn player_build_spawns_the_resolved_cli_not_the_running_exe() {
    if let Some(project) = std::env::var_os(PROJECT_ENV) {
        let mut state = EditorState::default();
        state.set_project("player-build", project.to_string_lossy().into_owned(), "Ready");
        let report = build_project_player(&state, &PlayerBuildOptions::default()).unwrap();
        assert_eq!(report.output_path, STAND_IN_OUTPUT);
        assert_eq!(report.executable_path.as_deref(), Some(STAND_IN_EXECUTABLE));
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let bin_dir = temp.path().join("bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    write_recording_cli(&bin_dir.join(acacia_paths::install::Tool::Cli.file_name()));
    let project = temp.path().join("project");
    let record = temp.path().join("record.txt");

    let thread = std::thread::current();
    let output = run_test_with_path(
        thread.name().unwrap(),
        &bin_dir,
        &[(PROJECT_ENV, &project), (RECORD_ENV, &record)],
    );

    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let recorded = std::fs::read_to_string(&record).expect("the resolved CLI was not run");
    let mut expected = player_build_args(&project.to_string_lossy(), &PlayerBuildOptions::default());
    expected.push("--json".to_string());
    assert_eq!(recorded.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn clean_args_name_the_role_profile_and_target_of_the_products() {
    let options = PlayerBuildOptions {
        profile: "release".into(),
        target: Some("web".into()),
        role: acacia_asset::RuntimeRole::Server,
        ..PlayerBuildOptions::default()
    };
    assert_eq!(
        player_clean_args("/projects/game", &options),
        [
            "clean",
            "--project",
            "/projects/game",
            "--role",
            "server",
            "--profile",
            "release",
            "--target",
            "web"
        ]
    );
    assert!(clean_project_player("", &options).is_err());
}
