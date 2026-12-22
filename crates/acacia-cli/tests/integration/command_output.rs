use acacia_editor_protocol::jobs::{Job, JobId, JobStatus, JobStore, new_session_id};
use std::{
    fs,
    io::Write as _,
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

use super::cli_support::{JOB_RECORDS, recorded_job};

#[test]
fn help_and_version_work_without_a_project_or_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    for (arguments, usage) in [
        (&["--help"][..], "Usage: acacia [OPTIONS] <COMMAND>"),
        (&["check", "--help"][..], "Usage: acacia check"),
        (&["pkg", "--help"][..], "Usage: acacia pkg [OPTIONS] <COMMAND>"),
    ] {
        let (stdout, stderr) = finished(run_cli(directory.path(), arguments), 0, arguments);
        assert!(stdout.contains(usage), "acacia {arguments:?} stdout: {stdout}");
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
        (&["unknown-command"][..], "unrecognized subcommand 'unknown-command'"),
    ] {
        let (stdout, stderr) = finished(run_cli(directory.path(), arguments), 2, arguments);
        assert_eq!(stdout, "", "acacia {arguments:?}");
        assert!(stderr.contains(diagnostic), "acacia {arguments:?} stderr: {stderr}");
        assert!(fs::read_dir(directory.path()).unwrap().next().is_none());
    }
}

#[test]
fn invalid_node_reports_the_requested_label_without_rewriting_the_source() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("staged node.acacia");
    let source = b"not a node file\n";
    fs::write(&path, source).unwrap();

    let arguments = ["check", "staged node.acacia", "--path-label", "assets/world.acacia"];
    let (stdout, stderr) = finished(run_cli(directory.path(), &arguments), 1, &arguments);
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("error: assets/world.acacia:"), "stderr: {stderr}");

    assert_eq!(fs::read(path).unwrap(), source);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn project_check_collects_node_errors_and_returns_a_json_report() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("acacia.toml"),
        r#"
[project]
name = "check-fixture"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    fs::create_dir_all(directory.path().join("assets/nested")).unwrap();
    fs::write(directory.path().join("assets/first.acacia"), "invalid node").unwrap();
    fs::write(directory.path().join("assets/nested/second.acacia"), "invalid node").unwrap();
    fs::write(directory.path().join("assets/texture.png"), "not a node").unwrap();
    let arguments = ["check", "--json"];
    let (stdout, _) = finished(run_cli(directory.path(), &arguments), 1, &arguments);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["checked"], 3);
    assert!(report["duration_ms"].as_f64().is_some_and(|ms| ms >= 0.0), "{report}");
    let errors = report["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 2, "{report}");
    assert!(errors[0].as_str().unwrap().contains("first.acacia"));
    assert!(errors[1].as_str().unwrap().contains("second.acacia"));
}

fn write_project(directory: &Path) {
    fs::write(
        directory.join("acacia.toml"),
        "[project]\nname = 'recorded'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
}

#[test]
fn the_json_report_of_a_project_command_is_the_result_its_job_record_keeps() {
    for (arguments, broken, code, status) in [
        (&["check", "--json"][..], false, 0, JobStatus::Succeeded),
        (&["check", "--json"], true, 1, JobStatus::Failed),
        (&["doctor", "--json"], false, 1, JobStatus::Failed),
        #[cfg(feature = "build")]
        (&["build", "--json", "--host", "missing"], false, 1, JobStatus::Failed),
    ] {
        let directory = tempfile::tempdir().unwrap();
        write_project(directory.path());
        if broken {
            fs::create_dir(directory.path().join("assets")).unwrap();
            fs::write(directory.path().join("assets/broken.acacia"), "invalid node").unwrap();
        }
        let (stdout, stderr) = finished(run_cli(directory.path(), arguments), code, arguments);
        let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        let job = recorded_job(directory.path()).unwrap();
        assert_eq!(job.status, status, "{arguments:?}: {job:?}");
        let result = job.result.unwrap();
        assert_eq!(result["value"], report, "{arguments:?}");
        let error = result["error"]["message"].as_str();
        assert_eq!(
            stderr,
            error.map_or(String::new(), |error| format!("error: {error}\n")),
            "{arguments:?}"
        );
    }
}

#[cfg(feature = "build")]
#[test]
fn clean_prints_the_folders_its_job_record_names() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    write_project(project);
    for product in ["builds/client/linux/dev", "builds/server/linux/dev"] {
        fs::create_dir_all(project.join(product)).unwrap();
    }
    let arguments = ["clean", "--role", "server"];
    let (stdout, stderr) = finished(run_cli(project, &arguments), 0, &arguments);
    assert_eq!(stderr, "");
    let job = recorded_job(project).unwrap();
    assert_eq!(job.status, JobStatus::Succeeded);
    let result = job.result.unwrap();
    let removed = result["value"]["removed"].as_array().unwrap();
    assert_eq!(removed.len(), 1, "{removed:?}");
    assert_eq!(stdout, format!("removed {}\n", removed[0].as_str().unwrap()));
    assert!(!project.join("builds/server/linux/dev").exists());
    assert!(project.join("builds/client/linux/dev").exists());
}

#[test]
fn pkg_list_prints_the_packages_its_job_record_names() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    write_project(project);
    fs::write(
        project.join("packages.lock"),
        format!(
            "version = {}\n\n[[package]]\nname = \"leaf\"\nversion = \"1.0.0\"\n\
            source = \"src\"\ncommit = \"aaaaaaaa\"\ndependencies = []\n",
            acacia_pkg::lockfile::LOCKFILE_VERSION
        ),
    )
    .unwrap();
    let arguments = ["pkg", "list"];
    let (stdout, stderr) = finished(run_cli(project, &arguments), 0, &arguments);
    assert_eq!(stderr, "");
    assert!(stdout.starts_with("leaf"), "{stdout}");
    let job = recorded_job(project).unwrap();
    assert_eq!(job.status, JobStatus::Succeeded);
    assert_eq!(job.label, "Acacia.Project.Packages.List");
    let result = job.result.unwrap();
    assert_eq!(result["value"]["locked"], true);
    assert_eq!(result["value"]["packages"][0]["name"], "leaf");
}

#[cfg(feature = "test")]
#[test]
fn a_test_list_that_cannot_discover_fails_its_job_with_the_printed_error() {
    let directory = tempfile::tempdir().unwrap();
    write_project(directory.path());
    let arguments = [
        "test",
        "list",
        "--suite",
        "engine",
        "--format",
        "json",
        "--build-timeout-secs",
        "5",
    ];
    let output = run_cli(directory.path(), &arguments);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let job = recorded_job(directory.path()).unwrap();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(job.label, "Acacia.Project.Test.List");
    assert_eq!(
        job.result.unwrap()["error"]["message"],
        stdout["error"]["message"],
        "{stdout}"
    );
}

#[cfg(feature = "import")]
#[test]
fn an_import_prints_the_report_its_job_record_keeps() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    write_project(project);
    let arguments = ["import", "--json"];
    let (stdout, stderr) = finished(run_cli(project, &arguments), 1, &arguments);
    assert_eq!(stdout, "");
    let job = recorded_job(project).unwrap();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(
        stderr,
        format!("error: {}\n", job.result.unwrap()["error"]["message"].as_str().unwrap())
    );

    super::support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    write_project(project);
    fs::create_dir(project.join("assets")).unwrap();
    let (stdout, _) = finished(run_cli(project, &arguments), 0, &arguments);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["executedCount"], 0);
    let job = recorded_job(project).unwrap();
    assert_eq!(job.status, JobStatus::Succeeded);
    assert_eq!(job.result.unwrap()["value"], report);
}

#[cfg(feature = "run")]
#[test]
fn a_run_that_cannot_start_fails_its_job_with_the_printed_error() {
    let directory = tempfile::tempdir().unwrap();
    write_project(directory.path());
    let arguments = ["run", "--role", "server", "--smoke-seconds", "1"];
    let (stdout, stderr) = finished(run_cli(directory.path(), &arguments), 1, &arguments);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "error: --smoke-seconds is not available for dedicated server runs\n"
    );
    let job = recorded_job(directory.path()).unwrap();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(
        stderr,
        format!("error: {}\n", job.result.unwrap()["error"]["message"].as_str().unwrap())
    );
}

#[test]
fn check_reads_a_staged_file_from_stdin() {
    let directory = tempfile::tempdir().unwrap();
    write_project(directory.path());
    let staged = directory.path().join("staged");
    for (source, label) in [
        (&b"invalid node"[..], None),
        (&b"invalid node"[..], Some("assets/world.acacia")),
        (&b"\xff"[..], None),
    ] {
        fs::write(&staged, source).unwrap();
        let mut arguments = vec!["check", "-", "--json"];
        arguments.extend(label.iter().flat_map(|label| ["--path-label", label]));
        let output = Command::new(env!("CARGO_BIN_EXE_acacia"))
            .current_dir(directory.path())
            .stdin(fs::File::open(&staged).unwrap())
            .args(&arguments)
            .output()
            .unwrap();
        let (stdout, stderr) = finished(output, 1, &arguments);
        let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(report["checked"], 1, "{report}");
        let errors = report["errors"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{report}");
        let error = errors[0].as_str().unwrap();
        assert_eq!(stderr, format!("error: {error}\n"));
        if source != b"\xff" {
            assert!(error.starts_with(&format!("{}: ", label.unwrap_or("-"))), "{error}");
        }
    }
}

#[test]
fn a_worker_ends_the_job_its_parent_made_and_prints_no_result() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    write_project(project);
    let session = new_session_id();
    let store = JobStore::open(project, &session).unwrap();
    let mut job = Job {
        job_id: JobId::new(&session, 1),
        label: "Check".into(),
        status: JobStatus::Running,
        progress_percent: 0,
        message: "Checking".into(),
        cancellation_requested: false,
        result: None,
        queued_at_ms: 1,
        started_at_ms: Some(1),
        duration_ms: None,
    };
    let worker = |job: &Job| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_acacia"))
            .args(["--worker-job", job.job_id.as_str()])
            .args(["internal", "route", "Acacia.Project.Check", "--project"])
            .arg(project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"source":"invalid node","pathLabel":"staged"})
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        drop(stdin);
        finished(output, 1, &["internal", "route"])
    };
    store.write(&job).unwrap();
    let (stdout, stderr) = worker(&job);
    assert_eq!(stdout, "");
    let ended = recorded_job(project).unwrap();
    assert_eq!((ended.status, ended.label.as_str()), (JobStatus::Failed, "Check"));
    let result = ended.result.unwrap();
    assert_eq!(result["value"]["checked"], 1);
    assert_eq!(
        stderr,
        format!("error: {}\n", result["error"]["message"].as_str().unwrap())
    );

    job.job_id = JobId::new(&session, 2);
    let (stdout, stderr) = worker(&job);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        format!(
            "error: the project has no running job '{}' for a worker to do\n",
            job.job_id
        )
    );
}

#[test]
fn check_without_a_path_checks_the_project_instead_of_reading_stdin() {
    let directory = tempfile::tempdir().unwrap();
    let arguments = ["check", "--json"];
    let (stdout, _) = finished(run_cli(directory.path(), &arguments), 1, &arguments);
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["checked"], 1);
    assert!(report["errors"][0].as_str().unwrap().contains("acacia.toml"));
    assert!(fs::read_dir(directory.path()).unwrap().next().is_none());
}

#[cfg(not(all(feature = "build", feature = "acacia-rendering3d")))]
#[test]
fn check_fails_on_component_from_unlinked_package() {
    let directory = tempfile::tempdir().unwrap();
    let world = directory.path().join("main.acacia");
    fs::write(
        &world,
        format!(
            r#"[node_file]
id = "970d7a7d-b4bd-49b3-9eb4-e15172f8f039"
name = "main"
format_version = {format}

[[node]]
id = "c7c09921-4f8c-4c18-bf44-5327e97c6c87"
name = "Directional Light"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
intensity = 100000.0
"#,
            format = acacia_node::NODE_FILE_FORMAT
        ),
    )
    .unwrap();
    let arguments = ["check", "main.acacia"];
    let (stdout, stderr) = finished(run_cli(directory.path(), &arguments), 1, &arguments);
    assert_eq!(stdout, "");
    assert!(stderr.contains("main.acacia"), "stderr: {stderr}");
    assert!(stderr.contains("Directional Light"), "stderr: {stderr}");
    assert!(stderr.contains("DirectionalLight3D"), "stderr: {stderr}");
    assert!(stderr.contains("no runtime descriptor registered"), "stderr: {stderr}");
}

#[cfg(all(feature = "build", feature = "acacia-rendering3d"))]
#[test]
fn check_rejects_invalid_and_accepts_valid_directional_light_component_data() {
    let directory = tempfile::tempdir().unwrap();
    let broken = directory.path().join("broken.acacia");
    fs::write(
        &broken,
        format!(
            r#"[node_file]
id = "970d7a7d-b4bd-49b3-9eb4-e15172f8f039"
name = "main"
format_version = {format}

[[node]]
id = "c7c09921-4f8c-4c18-bf44-5327e97c6c87"
name = "Directional Light"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
atmosphere_light = "None"
color = [1.0, 1.0, 1.0]
intensity = 100000.0
contact_shadows = false
angular_diameter = 0.53
shadow_resolution = 1024
"#,
            format = acacia_node::NODE_FILE_FORMAT
        ),
    )
    .unwrap();
    let arguments = ["check", "broken.acacia"];
    let (stdout, stderr) = finished(run_cli(directory.path(), &arguments), 1, &arguments);
    assert_eq!(stdout, "");
    assert!(stderr.contains("broken.acacia"), "stderr: {stderr}");
    assert!(stderr.contains("Directional Light"), "stderr: {stderr}");
    assert!(
        stderr.contains(
            "component deserialization error: \
             acacia_light3d::components::DirectionalLight3D: missing field `casts_shadows`"
        ),
        "stderr: {stderr}"
    );

    let valid = directory.path().join("valid.acacia");
    fs::write(
        &valid,
        format!(
            r#"[node_file]
id = "970d7a7d-b4bd-49b3-9eb4-e15172f8f039"
name = "main"
format_version = {format}

[[node]]
id = "c7c09921-4f8c-4c18-bf44-5327e97c6c87"
name = "Directional Light"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
atmosphere_light = "None"
color = [1.0, 1.0, 1.0]
intensity = 100000.0
casts_shadows = true
contact_shadows = false
angular_diameter = 0.53
shadow_resolution = 1024
__acacia = {{ enabled = true }}
"#,
            format = acacia_node::NODE_FILE_FORMAT
        ),
    )
    .unwrap();
    let arguments = ["check", "valid.acacia"];
    let (stdout, stderr) = finished(run_cli(directory.path(), &arguments), 0, &arguments);
    assert_eq!(stdout, "");
    assert!(stderr.contains("checked 1 input(s)"), "stderr: {stderr}");
}

#[test]
fn doctor_reports_missing_required_tools_without_modifying_the_project() {
    let directory = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let arguments = ["doctor", "--json"];
    let (stdout, _) = finished(
        run_cli_with_home(directory.path(), home.path(), &arguments),
        1,
        &arguments,
    );
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["ready"], false);
    assert!(report["duration_ms"].as_f64().is_some_and(|ms| ms >= 0.0), "{report}");
    let checks = report["checks"].as_array().unwrap();
    let cargo = checks.iter().find(|check| check["name"] == "cargo").unwrap();
    assert_eq!(cargo["available"], false);
    assert_eq!(cargo["required"], true);
    assert!(cargo["duration_ms"].as_f64().is_some_and(|ms| ms >= 0.0), "{cargo}");
    let dotnet = checks.iter().find(|check| check["name"] == "dotnet").unwrap();
    assert_eq!(dotnet["required"], false);
    assert_eq!(dotnet["available"], true);
    let detail = dotnet["detail"].as_str().unwrap();
    let pinned = acacia_scripting_build::pinned_dotnet_version();
    assert_eq!(
        detail,
        format!("pinned {pinned}: not provisioned; the first managed build downloads it")
    );
    assert!(fs::read_dir(directory.path()).unwrap().next().is_none());
    assert!(fs::read_dir(home.path()).unwrap().next().is_none());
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
    run_cli_command(directory, None, arguments)
}

fn run_cli_with_home(directory: &Path, home: &Path, arguments: &[&str]) -> Output {
    run_cli_command(directory, Some(home), arguments)
}

fn run_cli_command(directory: &Path, home: Option<&Path>, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"));
    if let Some(home) = home {
        command.env("ACACIA_HOME", home);
    }
    command
        .current_dir(directory)
        .env("PATH", directory)
        .env("NO_COLOR", "1")
        .env_remove(acacia_process_supervisor::TRACE_OUT_ENV)
        .env_remove(acacia_process_supervisor::TRACE_EPOCH_NS_ENV)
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

#[test]
fn trace_out_writes_chrome_trace_json_for_cli_doctor() {
    let directory = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let trace_path = directory.path().join("doctor.trace.json");
    let trace_arg = trace_path.to_str().unwrap();
    let arguments = ["--trace-out", trace_arg, "doctor", "--json"];
    let (stdout, _) = finished(
        run_cli_with_home(directory.path(), home.path(), &arguments),
        1,
        &arguments,
    );
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert!(report["duration_ms"].as_f64().is_some_and(|ms| ms >= 0.0), "{report}");

    let trace_raw = fs::read_to_string(&trace_path).expect("trace JSON written on CLI exit");
    let trace_doc: serde_json::Value = serde_json::from_str(&trace_raw).unwrap();
    let events = trace_doc["traceEvents"].as_array().expect("traceEvents array");
    assert!(
        events
            .iter()
            .any(|event| event["name"] == "doctor" && event["ph"] == "X"),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .filter(|event| event["name"] == "doctor_probe" && event["ph"] == "X")
            .count()
            >= 3,
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| event["name"] == "doctor_pinned_dotnet" && event["ph"] == "X"),
        "{events:?}"
    );
}

/// Run `command` until `ready`, then send it up to `signals` Ctrl-C until it ends.
#[cfg(unix)]
fn interrupted(command: &mut Command, mut signals: usize, ready: &dyn Fn() -> bool) -> std::process::ExitStatus {
    use std::os::unix::process::CommandExt;

    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "Ctrl-C did not end {command:?}");
        if signals > 0 && ready() {
            signals -= 1;
            // SAFETY: `kill` is given the id of a child this test owns and has not reaped.
            assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGINT) }, 0);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
#[test]
fn ctrl_c_cancels_a_command_and_the_tool_it_waits_for() {
    use std::os::unix::fs::PermissionsExt;

    #[cfg(feature = "build")]
    super::support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));
    for command in [
        "doctor",
        #[cfg(feature = "build")]
        "build",
        #[cfg(feature = "run")]
        "run",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path();
        write_project(project);
        acacia_project::cargo_workspace::write_default(project, &[]).unwrap();
        for tool in ["cargo", "rustc"] {
            let tool = project.join(tool);
            fs::write(&tool, "#!/bin/sh\n: > \"${0%/*}/started\"\nexec /bin/sleep 60\n").unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let inherited = std::env::var_os("PATH").unwrap();
        let path =
            std::env::join_paths(std::iter::once(project.to_path_buf()).chain(std::env::split_paths(&inherited)))
                .unwrap();
        let status = interrupted(
            Command::new(env!("CARGO_BIN_EXE_acacia"))
                .current_dir(project)
                .env("PATH", path)
                .env_remove("CARGO")
                .env_remove("RUSTC")
                .arg(command),
            1,
            &|| project.join("started").exists(),
        );
        assert_eq!(status.code(), Some(130), "{command}: {status}");
        let job = recorded_job(project).unwrap();
        assert_eq!(job.status, JobStatus::Cancelled, "{command}: {job:?}");
        assert!(job.cancellation_requested, "{command}");
        assert!(job.result.unwrap().get("value").is_none(), "{command}");
    }
}

#[cfg(unix)]
#[test]
fn a_second_ctrl_c_ends_a_command_that_does_not_heed_the_first() {
    use std::os::unix::ffi::OsStrExt;

    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    write_project(project);
    // Opening a pipe nobody writes to never returns.
    let pipe = std::ffi::CString::new(project.join("pipe.acacia").as_os_str().as_bytes()).unwrap();
    // SAFETY: `pipe` is a NUL-terminated path that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    let status = interrupted(
        Command::new(env!("CARGO_BIN_EXE_acacia"))
            .current_dir(project)
            .args(["check", "pipe.acacia"]),
        usize::MAX,
        &|| project.join(JOB_RECORDS).exists() && recorded_job(project).is_some(),
    );
    assert_eq!(status.code(), Some(130), "{status}");
    assert_eq!(recorded_job(project).unwrap().status, JobStatus::Interrupted);
}

#[cfg(unix)]
#[test]
fn check_watch_checks_again_on_a_change_and_stops_cleanly_on_ctrl_c() {
    use std::os::unix::process::CommandExt;

    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'watched'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    fs::create_dir(project.join("assets")).unwrap();
    let log = project.join("watch.log");
    let mut child = Command::new(env!("CARGO_BIN_EXE_acacia"))
        .current_dir(project)
        .args(["check", "--watch"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&log).unwrap())
        .process_group(0)
        .spawn()
        .unwrap();
    let checks = || fs::read_to_string(&log).unwrap().matches("checked ").count();
    let eventually = |what: &str, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(
                Instant::now() < deadline,
                "{what}: {}",
                fs::read_to_string(&log).unwrap()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    eventually("the first check never ran", &|| checks() == 1);
    fs::write(
        project.join("acacia.toml"),
        "[project]\nname = 'renamed'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    eventually("a saved manifest did not check again", &|| checks() == 2);

    // SAFETY: `kill` is given the id of a child this test owns and has not reaped.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGINT) }, 0);
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "Ctrl-C did not stop the watch");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success(), "{status}");
}
