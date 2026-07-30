use std::{
    fs::{self, File},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use acacia_node::parse_node_file;

use super::super::super::*;
use super::support::{
    build_probe_for_scope, NativeScriptProbeLibrary, TRACE_ATTACH, TRACE_DESTROY, TRACE_UPDATE_1,
    TRACE_UPDATE_2,
};

const CHILD_ID: &str = "11000000-0000-0000-0000-000000000002";
const HELPER_ENV: &str = "ACACIA_ACCEPTANCE_NATIVE_LIFECYCLE_HELPER";
const HELPER_TEST: &str = "scenario::tests::scripting_persistence_network::native_scripts::\
                          lifecycle::native_script_lifecycle_subprocess_helper";
const HELPER_TIMEOUT: Duration = Duration::from_secs(300);
const NATIVE_SCRIPT_WORLD: &str = r#"
[node_file]
id = "11000000-0000-0000-0000-000000000000"
name = "native-script-lifecycle"
format_version = 1

[[node]]
id = "11000000-0000-0000-0000-000000000001"
name = "Root"
dimension = "3d"

[[node]]
id = "11000000-0000-0000-0000-000000000002"
name = "ScriptedChild"
parent = "11000000-0000-0000-0000-000000000001"
dimension = "3d"

[node.scripts."acacia_acceptance_native_script_probe::LifecycleProbe"]
"#;

#[test]
fn runtime_play_observes_exact_native_callback_trace_and_scripted_child_despawn() {
    let result = run_lifecycle_subprocess();
    assert!(
        result.status.success(),
        "native lifecycle contract failed in its contained child ({status})\nstdout:\n{stdout}\n\
         stderr:\n{stderr}",
        status = result.status,
        stdout = result.stdout,
        stderr = result.stderr,
    );
}

#[test]
#[ignore = "subprocess helper"]
fn native_script_lifecycle_subprocess_helper() {
    assert_eq!(
        std::env::var_os(HELPER_ENV).as_deref(),
        Some(std::ffi::OsStr::new("1")),
        "native lifecycle helper requires its parent-owned marker"
    );
    exercise_runtime_play_lifecycle();
}

fn exercise_runtime_play_lifecycle() {
    let (mut scope, _) = installed_scope("falling_body");
    let source_identity = scope.plan().fixture().clone();
    let scenario_root = install_planned_workspace(&mut scope);
    let working_root = scope.fixture().unwrap().working_root().to_owned();
    let built = build_probe_for_scope(&mut scope, &scenario_root);
    write_native_plugin_project(&working_root, built.plugin_root());

    let probe = NativeScriptProbeLibrary::load(built.dylib_path()).unwrap();
    probe.reset().unwrap();
    let world = parse_node_file(NATIVE_SCRIPT_WORLD).unwrap();

    let entered = scope.runtime_play_mut().unwrap().enter(&world).unwrap();
    assert_eq!(entered.frame, 0);
    assert_eq!(
        probe.trace().unwrap(),
        [TRACE_ATTACH],
        "Awake is the fixture's successful-attachment observation"
    );

    let stepped = scope.runtime_play_mut().unwrap().step(2).unwrap();
    assert_eq!(stepped.frame, 2);
    assert_eq!(
        probe.trace().unwrap(),
        [TRACE_ATTACH, TRACE_UPDATE_1, TRACE_UPDATE_2, TRACE_DESTROY,],
        "the second Update must enqueue self-despawn and teardown must run in the same flush"
    );

    let snapshot = scope.runtime_play().unwrap().snapshot().unwrap();
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .map(|node| node.name.as_str())
            .collect::<Vec<_>>(),
        ["Root"],
        "only the stable parent remains in the public RuntimePlay snapshot"
    );
    assert!(
        snapshot
            .nodes
            .iter()
            .all(|node| node.id.to_string() != CHILD_ID),
        "the exact scripted child entity must be absent after its second update"
    );

    scope.runtime_play_mut().unwrap().exit().unwrap();
    drop(probe);
    let report = scope.teardown().unwrap();
    assert!(report.is_success(), "{report}");
    assert!(!scenario_root.exists());
    source_identity
        .validate_current_source()
        .expect("the source fixture must remain unchanged");
}

struct LifecycleSubprocessResult {
    status: std::process::ExitStatus,
    stdout: String,
    stderr: String,
}

fn run_lifecycle_subprocess() -> LifecycleSubprocessResult {
    let log_root = unique_feature_directory().join("native-lifecycle-child");
    fs::create_dir_all(&log_root).expect("native lifecycle child log root must be created");
    let stdout_path = log_root.join("stdout.log");
    let stderr_path = log_root.join("stderr.log");
    let stdout = File::create(&stdout_path).expect("native lifecycle stdout log must be created");
    let stderr = File::create(&stderr_path).expect("native lifecycle stderr log must be created");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            HELPER_TEST,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HELPER_ENV, "1")
        .env("RUST_BACKTRACE", "1")
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));

    let mut processes = ScenarioProcessRegistry::default();
    let process = processes
        .spawn("native-lifecycle-child", &mut command)
        .expect("native lifecycle child must spawn in process containment");
    let child_pid = processes.root_pid(process).unwrap();
    let wait = processes.wait_for_exit(process, HELPER_TIMEOUT);
    let terminate = processes.terminate_all();
    let reap = processes.reap_all();
    let stdout = fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = fs::read_to_string(&stderr_path).unwrap_or_default();
    remove_child_fixture_roots(child_pid);
    fs::remove_dir_all(&log_root).expect("native lifecycle child log root must be removable");
    assert!(
        terminate.failures.is_empty(),
        "native lifecycle child termination failed: {:?}",
        terminate.failures
    );
    assert!(
        reap.failures.is_empty(),
        "native lifecycle child reaping failed: {:?}",
        reap.failures
    );
    assert!(
        processes.all_reaped(),
        "native lifecycle child containment must be fully reaped"
    );
    LifecycleSubprocessResult {
        status: wait.unwrap_or_else(|error| {
            panic!(
                "native lifecycle child did not exit within {HELPER_TIMEOUT:?}: {error}\n\
                 stdout:\n{stdout}\nstderr:\n{stderr}"
            )
        }),
        stdout,
        stderr,
    }
}

fn remove_child_fixture_roots(child_pid: u32) {
    let prefix = format!("acacia-acceptance-fixture-{child_pid}-");
    for entry in fs::read_dir(std::env::temp_dir())
        .expect("native lifecycle cleanup must inspect the temporary directory")
    {
        let entry = entry.expect("native lifecycle cleanup must inspect each temporary entry");
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(&prefix) {
            continue;
        }
        let path = entry.path();
        assert!(
            path.is_dir(),
            "native lifecycle fixture cleanup target must be a directory: {}",
            path.display()
        );
        remove_explicit_child_fixture(&path);
    }
}

fn remove_explicit_child_fixture(path: &Path) {
    fs::remove_dir_all(path).unwrap_or_else(|error| {
        panic!(
            "remove contained native lifecycle fixture {}: {error}",
            path.display()
        )
    });
}

fn write_native_plugin_project(project_root: &Path, plugin_root: &Path) {
    let plugin_path = plugin_root.display().to_string();
    assert!(
        !plugin_path.contains('\''),
        "the test project uses a TOML literal path"
    );
    fs::write(
        project_root.join("acacia.toml"),
        format!(
            r#"[project]
name = "native-script-lifecycle"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[native_plugins]
native_script_probe = {{ path = '{plugin_path}', importers = false }}
"#
        ),
    )
    .expect("native-script lifecycle project manifest must be written");
}
