#[test]
fn step_run_writes_stdout_and_stderr_logs() {
    let temp = tempfile::tempdir().unwrap();
    let step = test_step(
        "controlled output",
        "sh",
        vec!["-c", "printf stdout-line; printf stderr-line >&2"],
    );

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(report.outcome, StepOutcome::Passed);
    let stdout = std::fs::read_to_string(report.stdout_log.unwrap()).unwrap();
    let stderr = std::fs::read_to_string(report.stderr_log.unwrap()).unwrap();
    assert_eq!(stdout, "stdout-line");
    assert_eq!(stderr, "stderr-line");
}

#[test]
fn workspace_environment_paths_are_resolved_absolutely() {
    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/fixture-worker");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"worker").unwrap();
    let step = test_step(
        "absolute worker environment",
        "sh",
        vec!["-c", "printf %s \"$WORKER\""],
    )
    .with_workspace_env("WORKER", "target/fixture-worker")
    .requiring_workspace_artifact("target/fixture-worker");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(report.outcome, StepOutcome::Passed);
    let resolved = std::fs::read_to_string(report.stdout_log.unwrap()).unwrap();
    assert!(std::path::Path::new(&resolved).is_absolute());
    assert_eq!(std::path::Path::new(&resolved), artifact);
    assert!(report
        .command
        .contains(&"WORKER=<workspace>/target/fixture-worker".to_string()));
}

#[test]
fn successful_process_without_declared_artifact_fails() {
    let temp = tempfile::tempdir().unwrap();
    let step = test_step("missing artifact", "true", vec![])
        .producing_workspace_artifact("target/missing");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("missing output must fail");
    };
    assert!(message.contains("declared artifact was not produced"));
    assert!(message.contains(&temp.path().join("target/missing").display().to_string()));
}

#[test]
fn stale_preexisting_artifact_does_not_satisfy_a_noop_producer() {
    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/stale");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"old").unwrap();
    let step =
        test_step("noop producer", "true", vec![]).producing_workspace_artifact("target/stale");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert!(matches!(report.outcome, StepOutcome::Failed(_)));
    assert!(!artifact.exists(), "the stale artifact must be removed");
}

#[cfg(unix)]
#[test]
fn stale_trx_evidence_does_not_satisfy_a_successful_dotnet_process() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake_dotnet = bin.join("dotnet");
    std::fs::write(&fake_dotnet, b"#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&fake_dotnet, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path: &'static str = Box::leak(bin.to_str().unwrap().to_owned().into_boxed_str());

    const TRX_DIRECTORY: &str = "target/acacia-dev/dotnet-test-results/stale-evidence";
    const TRX_PATH: &str = "target/acacia-dev/dotnet-test-results/stale-evidence/results.trx";
    let stale = temp.path().join(TRX_PATH);
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, b"<TestRun />").unwrap();
    let command = DotnetTestCommand::new(
        "Tests.csproj",
        None,
        None,
        Vec::new(),
        DotnetTrxArtifact::new(TRX_DIRECTORY, TRX_PATH),
    );
    let args = command.args();
    let step = Step::command(
        "test.stale-trx-evidence",
        "stale TRX evidence",
        "dotnet",
        args,
    )
    .with_evidence(EvidencePolicy::dotnet_test(
        command,
        vec![DotnetTestIdentity::fact("Acacia.Tests.Contract")],
        1,
        None,
    ))
    .producing_workspace_evidence(TRX_PATH)
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .with_env("PATH", path);

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("a stale TRX artifact must not qualify a successful process");
    };
    assert!(
        message.contains("declared artifact was not produced"),
        "{message}"
    );
    assert!(
        !stale.exists(),
        "the stale TRX must be removed before execution"
    );
}

#[cfg(unix)]
#[test]
fn declared_executable_must_be_nonempty_and_executable() {
    let temp = tempfile::tempdir().unwrap();
    let empty = test_step(
        "empty executable",
        "sh",
        vec!["-c", "mkdir -p target; : > target/worker"],
    )
    .producing_workspace_executable("target/worker");
    let report = empty
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    let StepOutcome::Failed(message) = report.outcome else {
        panic!("an empty executable artifact must fail");
    };
    assert!(message.contains("is empty"), "{message}");

    let not_executable = test_step(
        "non-executable file",
        "sh",
        vec!["-c", "printf worker > target/worker"],
    )
    .producing_workspace_executable("target/worker");
    let report = not_executable
        .run(
            temp.path(),
            &StepRunConfig {
                index: 1,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    let StepOutcome::Failed(message) = report.outcome else {
        panic!("a non-executable artifact must fail");
    };
    assert!(message.contains("is not executable"), "{message}");
}

#[cfg(unix)]
#[test]
fn executable_requirement_accepts_only_a_valid_worker() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/worker");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"worker").unwrap();
    std::fs::set_permissions(&artifact, std::fs::Permissions::from_mode(0o755)).unwrap();
    let step = test_step("valid executable", "true", vec![])
        .requiring_workspace_executable("target/worker");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(report.outcome, StepOutcome::Passed);
}

#[test]
fn missing_required_artifact_fails_before_starting_the_process() {
    let temp = tempfile::tempdir().unwrap();
    let step = test_step("requires worker", "false", vec![])
        .requiring_workspace_artifact("target/missing");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("missing requirement must fail");
    };
    assert!(message.contains("required artifact is invalid"));
    assert!(message.contains(&temp.path().join("target/missing").display().to_string()));
}

#[test]
fn required_artifact_mutation_invalidates_a_successful_process() {
    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/input");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"before").unwrap();
    let step = test_step(
        "mutating consumer",
        "sh",
        vec!["-c", "printf after > target/input"],
    )
    .requiring_workspace_artifact("target/input");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("a consumer that mutates its required artifact must fail");
    };
    assert_eq!(message, "required artifact changed during execution");
}

#[test]
fn required_artifact_deletion_invalidates_a_successful_process() {
    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/input");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"before").unwrap();
    let step = test_step("deleting consumer", "sh", vec!["-c", "rm target/input"])
        .requiring_workspace_artifact("target/input");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("a consumer that deletes its required artifact must fail");
    };
    assert!(message.contains("required artifact changed during execution"));
    assert!(message.contains("target/input"), "{message}");
}

#[test]
fn workspace_artifact_paths_cannot_escape_the_workspace() {
    let temp = tempfile::tempdir().unwrap();
    let step =
        test_step("escaping artifact", "true", vec![]).requiring_workspace_artifact("../tool");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("escaping artifact path must fail");
    };
    assert!(
        message.contains("must stay beneath the workspace"),
        "{message}"
    );
}

#[test]
fn workspace_environment_paths_cannot_escape_the_workspace() {
    let temp = tempfile::tempdir().unwrap();
    let step =
        test_step("escaping environment", "true", vec![]).with_workspace_env("WORKER", "../worker");

    let error = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap_err();

    assert!(error.contains("must stay beneath the workspace"), "{error}");
}

#[cfg(unix)]
#[test]
fn workspace_artifact_paths_cannot_escape_through_symlinks() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), temp.path().join("linked")).unwrap();
    let step =
        test_step("symlink escape", "true", vec![]).requiring_workspace_artifact("linked/tool");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("symlink escape must fail");
    };
    assert!(message.contains("escapes through a symlink"), "{message}");
}

#[cfg(unix)]
#[test]
fn workspace_artifact_paths_reject_symlinks_that_stay_inside_the_workspace() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/worker");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"worker").unwrap();
    symlink(&artifact, temp.path().join("linked-worker")).unwrap();
    let step =
        test_step("in-tree symlink", "true", vec![]).requiring_workspace_artifact("linked-worker");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(message) = report.outcome else {
        panic!("an in-tree artifact symlink must fail");
    };
    assert!(message.contains("contains a symbolic link"), "{message}");
}
