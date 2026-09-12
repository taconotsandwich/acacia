use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

use assert_cmd::assert::OutputAssertExt;
use predicates::str::{contains, starts_with};

#[test]
fn help_and_version_work_without_a_project_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    for (arguments, usage) in [
        (&["--help"][..], "Usage: acacia <COMMAND>"),
        (
            &["validate-node", "--help"][..],
            "Usage: acacia validate-node",
        ),
        (&["pkg", "--help"][..], "Usage: acacia pkg <COMMAND>"),
    ] {
        run_cli(directory.path(), arguments)
            .assert()
            .append_context("arguments", format!("{arguments:?}"))
            .success()
            .stdout(contains(usage))
            .stderr(b"" as &[u8]);
    }
    for version in ["--version", "-V"] {
        run_cli(directory.path(), &[version])
            .assert()
            .success()
            .stdout(format!("acacia {}\n", acacia_engine_identity::ENGINE_DESCRIPTION).into_bytes())
            .stderr(b"" as &[u8]);
    }
    assert!(fs::read_dir(directory.path()).unwrap().next().is_none());
}

#[test]
fn invalid_arguments_fail_before_creating_project_files() {
    let directory = tempfile::tempdir().unwrap();
    for (arguments, diagnostic) in [
        (&["--unknown"][..], "unexpected argument '--unknown'"),
        (
            &["new", "unexpected-project", "--unknown"][..],
            "unexpected argument '--unknown'",
        ),
        (
            &["unknown-command"][..],
            "unrecognized subcommand 'unknown-command'",
        ),
    ] {
        run_cli(directory.path(), arguments)
            .assert()
            .append_context("arguments", format!("{arguments:?}"))
            .code(2)
            .stdout(b"" as &[u8])
            .stderr(contains(diagnostic));
        assert!(fs::read_dir(directory.path()).unwrap().next().is_none());
    }
}

#[test]
fn invalid_node_reports_the_requested_label_without_rewriting_the_source() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("staged node.acacia");
    let source = b"not a node file\n";
    fs::write(&path, source).unwrap();

    run_cli(
        directory.path(),
        &[
            "validate-node",
            "staged node.acacia",
            "--path-label",
            "assets/world.acacia",
        ],
    )
    .assert()
    .code(1)
    .stdout(b"" as &[u8])
    .stderr(starts_with("error: assets/world.acacia:"));

    assert_eq!(fs::read(path).unwrap(), source);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

fn run_cli(directory: &Path, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"));
    command
        .current_dir(directory)
        .env("PATH", directory)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .args(arguments);
    acacia_process_supervisor::run_captured(
        &mut command,
        &format!("acacia {arguments:?}"),
        Some(Instant::now() + Duration::from_secs(15)),
        &|| false,
    )
    .unwrap_or_else(|error| panic!("{error}"))
}
