use super::command_help::benchmark_command;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const DEADLINE: Duration = Duration::from_secs(30);

struct Process {
    child: Option<Child>,
}

impl Process {
    fn start(mut command: Command) -> Self {
        command
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Self {
            child: Some(command.spawn().unwrap()),
        }
    }

    fn running(&mut self) -> bool {
        self.child.as_mut().unwrap().try_wait().unwrap().is_none()
    }

    fn finish(mut self) -> Output {
        let deadline = Instant::now() + DEADLINE;
        while self.running() {
            assert!(
                Instant::now() < deadline,
                "benchmark process exceeded deadline"
            );
            thread::sleep(Duration::from_millis(10));
        }
        self.child.take().unwrap().wait_with_output().unwrap()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = Command::new("kill")
                .args(["-KILL", "--"])
                .arg(format!("-{}", child.id()))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn success(output: Output) {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn command(root: &Path, home: &Path, arguments: &[&str]) -> Command {
    let mut command = benchmark_command();
    command
        .current_dir(root)
        .env("ACACIA_BENCH_HOME", home)
        .args(arguments);
    command
}

fn invoke(root: &Path, home: &Path, arguments: &[&str]) {
    success(Process::start(command(root, home, arguments)).finish());
}

fn workspace(root: &Path, value: u64) -> PathBuf {
    fs::create_dir_all(root.join("workload")).unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace]\nmembers=[]\n").unwrap();
    let mut git = Command::new("git");
    git.args(["init", "--quiet"])
        .arg(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    success(Process::start(git).finish());
    fs::write(
        root.join("workload/main.sh"),
        r#"set -eu
if [ -n "${BENCH_TEST_READY:-}" ]; then
    printf '%s\n' ready > "$BENCH_TEST_READY"
    remaining=10000
    while [ ! -f "$BENCH_TEST_RELEASE" ]; do
        remaining=$((remaining - 1))
        [ "$remaining" -gt 0 ] || exit 9
        sleep 0.01
    done
fi
value=$(cat "$(dirname "$0")/value.txt")
printf '{"case":"%s","metric":"count","value":%s}\n' "$1" "$value" >> "$ACACIA_BENCH_OUTPUT"
"#,
    )
    .unwrap();
    fs::write(root.join("workload/value.txt"), value.to_string()).unwrap();
    let registry = crate::test_support::registry_text(
        r#"schema_version = 1
sets = ["fixture"]
[[targets]]
id = "fixture-workload"
sets = ["fixture"]
runner = "command"
source = "workload"
command = ["sh", "{output}/workload/main.sh", "fixture.work"]
cases = ["fixture.work"]
metric = "count"
"#,
    )
    .unwrap();
    fs::write(root.join("benchmarks.toml"), registry).unwrap();
    fs::canonicalize(root).unwrap()
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn namespace(home: &Path, root: &Path) -> PathBuf {
    fs::read_dir(home.join("namespaces"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            let metadata = read(&path.join("namespace.json"));
            serde_json::from_value::<PathBuf>(metadata["root"].clone()).unwrap() == root
        })
        .unwrap()
}

fn artifacts(namespace: &Path) -> Vec<PathBuf> {
    fs::read_dir(namespace.join("artifacts"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[test]
fn separate_benchmark_processes_share_inputs_without_pruning_an_active_namespace() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let first_root = workspace(&temporary.path().join("first"), 11);
    let second_root = workspace(&temporary.path().join("second"), 22);
    let ready = temporary.path().join("ready");
    let release = temporary.path().join("release");
    let mut first_command = command(&first_root, &home, &["run", "fixture", "--repeat=1"]);
    first_command
        .env("BENCH_TEST_READY", &ready)
        .env("BENCH_TEST_RELEASE", &release);
    let mut first = Process::start(first_command);
    let deadline = Instant::now() + DEADLINE;
    while !ready.is_file() {
        assert!(
            first.running(),
            "first benchmark ended before reaching its barrier"
        );
        assert!(
            Instant::now() < deadline,
            "first benchmark never reached its barrier"
        );
        thread::sleep(Duration::from_millis(10));
    }

    let first_namespace = namespace(&home, &first_root);
    let first_artifacts = artifacts(&first_namespace);
    assert!(!first_artifacts.is_empty());
    let mut first_objects = BTreeSet::new();
    for artifact in &first_artifacts {
        let objects = read(&artifact.join("objects.json"));
        for hash in objects.as_object().unwrap().values() {
            first_objects.insert(home.join("objects").join(hash.as_str().unwrap()));
        }
    }
    assert!(!first_objects.is_empty());

    let second = Process::start(command(&second_root, &home, &["build", "fixture"]));
    success(second.finish());
    assert!(
        first.running(),
        "second build waited for the first run to end"
    );
    let second_namespace = namespace(&home, &second_root);
    assert_ne!(first_namespace, second_namespace);
    for path in first_artifacts.iter().chain(&first_objects) {
        assert!(
            path.exists(),
            "second build pruned active input {}",
            path.display()
        );
    }
    assert!(first_namespace.join("prepared/set-fixture.json").is_file());
    assert!(second_namespace.join("prepared/set-fixture.json").is_file());

    fs::write(release, "continue").unwrap();
    success(first.finish());
    invoke(&second_root, &home, &["run", "fixture", "--repeat=1"]);
    for (root, scope, expected, baseline) in [
        (&first_root, &first_namespace, 11.0, "first-reference"),
        (&second_root, &second_namespace, 22.0, "second-reference"),
    ] {
        let latest = scope.join("runs/fixture.json");
        assert_eq!(read(&latest)["samples"][0]["values"][0], expected);
        invoke(
            root,
            &home,
            &[
                "compare",
                "fixture",
                "--baseline",
                baseline,
                "--set-baseline",
                "--reason",
                "Verify independent process namespaces sharing a store",
            ],
        );
        invoke(
            root,
            &home,
            &["run", "fixture", "--repeat=1", "--baseline", baseline],
        );
        let retained = read(&latest);
        assert_eq!(retained["samples"][0]["values"][0], expected);
        assert_eq!(retained["reference"][0]["values"][0], expected);
        invoke(root, &home, &["compare", "fixture", "--baseline", baseline]);
    }
    assert!(first_namespace.join("runs/fixture.json").is_file());
    assert!(second_namespace.join("runs/fixture.json").is_file());
}
