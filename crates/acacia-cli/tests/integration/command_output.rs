use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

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
        let (stdout, stderr) = finished(run_cli(directory.path(), arguments), 0, arguments);
        assert!(
            stdout.contains(usage),
            "acacia {arguments:?} stdout: {stdout}"
        );
        assert_eq!(stderr, "", "acacia {arguments:?}");
    }
    for version in ["--version", "-V"] {
        let (stdout, stderr) = finished(run_cli(directory.path(), &[version]), 0, &[version]);
        assert_eq!(
            stdout,
            format!("acacia {}\n", acacia_engine_identity::ENGINE_DESCRIPTION)
        );
        assert_eq!(stderr, "", "acacia {version}");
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
        let (stdout, stderr) = finished(run_cli(directory.path(), arguments), 2, arguments);
        assert_eq!(stdout, "", "acacia {arguments:?}");
        assert!(
            stderr.contains(diagnostic),
            "acacia {arguments:?} stderr: {stderr}"
        );
        assert!(fs::read_dir(directory.path()).unwrap().next().is_none());
    }
}

#[test]
fn invalid_node_reports_the_requested_label_without_rewriting_the_source() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("staged node.acacia");
    let source = b"not a node file\n";
    fs::write(&path, source).unwrap();

    let arguments = [
        "validate-node",
        "staged node.acacia",
        "--path-label",
        "assets/world.acacia",
    ];
    let (stdout, stderr) = finished(run_cli(directory.path(), &arguments), 1, &arguments);
    assert_eq!(stdout, "");
    assert!(
        stderr.starts_with("error: assets/world.acacia:"),
        "stderr: {stderr}"
    );

    assert_eq!(fs::read(path).unwrap(), source);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

/// Checks the exit code and returns stdout and stderr as text.
fn finished(output: Output, code: i32, arguments: &[&str]) -> (String, String) {
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "acacia {arguments:?}\nstdout: {stdout}\nstderr: {stderr}"
    );
    (stdout, stderr)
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
