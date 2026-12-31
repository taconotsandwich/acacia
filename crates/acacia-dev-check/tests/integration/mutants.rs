use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[cfg(target_os = "linux")]
mod fixtures;
mod gate;
mod host_files;
mod ledger;
mod memory;
mod outcomes;
mod profile;
#[cfg(target_os = "linux")]
mod runner;

const LEDGER: &str = ".config/mutants-uncounted.tsv";
const SAMPLES: &str = ".config/mutants-samples.tsv";
const UNLISTED: &str = ".config/mutants-unlisted.tsv";

/// The `systemd-run` arguments of the capped scope each test process runs in.
const SCOPE: [&str; 10] = [
    "--user",
    "--scope",
    "--quiet",
    "--collect",
    "-p",
    "Delegate=yes",
    "-p",
    "MemoryMax=8G",
    "-p",
    "MemorySwapMax=0",
];

/// A throwaway git checkout and the temporary root its mutation runs place
/// feature-coverage source copies and diffs under, both in one temporary
/// directory so nothing outlives the test, killed runs included.
struct Repository {
    _directory: tempfile::TempDir,
    checkout: PathBuf,
    temporary: PathBuf,
}

impl Repository {
    fn empty() -> Self {
        let directory = tempfile::Builder::new()
            .prefix("mutation-workspace-")
            .tempdir()
            .unwrap();
        let checkout = directory.path().join("mutation workspace");
        let temporary = directory.path().join("temporary");
        fs::create_dir(&checkout).unwrap();
        fs::create_dir(&temporary).unwrap();
        Self {
            _directory: directory,
            checkout,
            temporary,
        }
    }

    fn path(&self) -> &Path {
        &self.checkout
    }

    fn temporary(&self) -> &Path {
        &self.temporary
    }
}

fn repository() -> Repository {
    repository_of("mutation-diff-fixture")
}

/// A git repository of one package, `package`, whose library is
/// `source file.rs`.
fn repository_of(package: &str) -> Repository {
    let root = Repository::empty();
    fs::write(
        root.path().join("Cargo.toml"),
        format!(
            "[package]\nname = '{package}'\nversion = '0.1.0'\nedition = '2021'\n[lib]\npath = 'source file.rs'\n\
             [workspace]\n"
        ),
    )
    .unwrap();
    fs::write(root.path().join("mutants.toml"), "gitignore = true\n").unwrap();
    fs::create_dir(root.path().join(".config")).unwrap();
    fs::write(root.path().join(LEDGER), "# package\tmutant\tcategory\treason\n").unwrap();
    fs::write(root.path().join(SAMPLES), "# package\tshards\n").unwrap();
    fs::write(root.path().join(UNLISTED), "# package\tsource\tkind\n").unwrap();
    fs::write(root.path().join("source file.rs"), "fn original() {}\n").unwrap();
    fs::write(root.path().join("unused.rs"), "pub fn unused() {}\n").unwrap();
    let output = Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline"])
        .current_dir(root.path())
        .env("TMPDIR", root.temporary())
        .env("TEMP", root.temporary())
        .env("TMP", root.temporary())
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    git(root.path(), &["init", "--initial-branch=main"]);
    git(root.path(), &["add", "."]);
    git(
        root.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "fixture",
        ],
    );
    root
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The gate, without the GPU variables of whoever runs these tests: a run
/// passes cargo-mutants only the ones its own gpu-tier steps set.
fn gate_command(root: &Repository) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia-dev-check"));
    command
        .current_dir(root.path())
        .env_remove("ACACIA_REQUIRE_GPU")
        .env_remove("ACACIA_GPU_TEST_ADAPTER")
        .env_remove("LP_NUM_THREADS")
        .env("TMPDIR", root.temporary())
        .env("TEMP", root.temporary())
        .env("TMP", root.temporary());
    command
}

fn run(root: &Repository, args: &[&str]) -> Output {
    gate_command(root)
        .args(["mutants", "--host-tiers", "host", "--cross-tiers", "web"])
        .args(args)
        .output()
        .unwrap()
}

fn fake_cargo_run(root: &Repository, args: &[&str]) -> Output {
    fake_cargo_run_with_plan(
        root,
        args,
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}}],"left_out":[]}"#,
        0,
    )
}

fn fake_cargo_run_with_plan(root: &Repository, args: &[&str], plan: &str, baseline_status: i32) -> Output {
    fake_tools_run(root, args, plan, baseline_status, true)
}

/// A run with fake cargo and just, like `fake_cargo_run`, and the host's
/// own `systemd-run`.
fn host_scope_run(root: &Repository, args: &[&str]) -> Output {
    fake_tools_run(
        root,
        args,
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}}],"left_out":[]}"#,
        0,
        false,
    )
}

fn fake_tools_run(root: &Repository, args: &[&str], plan: &str, baseline_status: i32, fake_scope: bool) -> Output {
    fake_tools_command(root, args, plan, baseline_status, fake_scope)
        .output()
        .unwrap()
}

fn fake_tools_command(root: &Repository, args: &[&str], plan: &str, baseline_status: i32, fake_scope: bool) -> Command {
    let bin = root.path().join("tools");
    fs::create_dir_all(&bin).unwrap();
    acacia_process_supervisor::write_executable(&bin.join("cargo-mutants"), "#!/bin/sh\nexit 0\n".as_bytes())
        .expect("write the executable");
    acacia_process_supervisor::write_executable(
        &bin.join("cargo"),
        r#"#!/bin/sh
case "$1" in
metadata|check|test) exec "$REAL_CARGO" "$@" --offline ;;
mutants) shift ;;
*) exit 90 ;;
esac
for arg in "$@"; do
    if [ "$arg" = --list-files ]; then
        PATH="$REAL_PATH" exec "$REAL_CARGO" mutants "$@"
    fi
    if [ "$arg" = --list ]; then
        printf '%s\n' "$@" > "$MUTATION_CALLER/list-args"
        if [ -f "$MUTATION_CALLER/listed.json" ]; then
            exec /bin/cat "$MUTATION_CALLER/listed.json"
        fi
        printf '[]\n'
        exit 0
    fi
done
printf '%s\n' "$@" > "$MUTATION_CALLER/mutants-args"
pwd -P > "$MUTATION_CALLER/source-path"
printf '%s' "$CARGO_TARGET_DIR" > "$MUTATION_CALLER/target-dir"
printf '%s' "${MUTATION_FIXTURE-unset}" > "$MUTATION_CALLER/fixture-env"
printf '%s|%s|%s' \
    "${ACACIA_REQUIRE_GPU-unset}" "${ACACIA_GPU_TEST_ADAPTER-unset}" "${LP_NUM_THREADS-unset}" \
    > "$MUTATION_CALLER/gpu-env"
if [ -n "${MUTATION_FREE_FOLDER-}" ]; then
    if flock -n -x "$MUTATION_FREE_FOLDER.lock" true; then
        printf 'free' > "$MUTATION_CALLER/lock-in-mutants"
    else
        printf 'held' > "$MUTATION_CALLER/lock-in-mutants"
    fi
fi
if [ -L target/acacia-dev/baseline-fixtures ]; then
    readlink target/acacia-dev/baseline-fixtures > "$MUTATION_CALLER/fixture-link"
    /bin/cat target/acacia-dev/baseline-fixtures/artifact > "$MUTATION_CALLER/fixture-content"
fi
if [ -L "$CARGO_TARGET_DIR/build/debug/deps/acacia-import-worker" ]; then
    readlink "$CARGO_TARGET_DIR/build/debug/deps/acacia-import-worker" > "$MUTATION_CALLER/staged-link"
fi
if [ -f "$MUTATION_CALLER/hang" ]; then
    printf '%s' "$$" > "$MUTATION_CALLER/hung"
    exec /bin/sleep 30
fi
output=
while [ "$#" -gt 0 ]; do
    if [ "$1" = --in-diff ]; then
        printf '%s' "$2" > "$MUTATION_CALLER/diff-path"
        /bin/cat "$2" > "$MUTATION_CALLER/received.diff"
    fi
    if [ "$1" = --output ]; then
        output=$2
    fi
    shift
done
if [ -f "$MUTATION_CALLER/lose-scope" ]; then
    : > "$MUTATION_CALLER/no-scope"
fi
if [ -f "$MUTATION_CALLER/no-mutants" ]; then
    exit 0
fi
if [ -f "$MUTATION_CALLER/outcomes.json" ]; then
    /bin/mkdir -p "$output/mutants.out"
    /bin/cp "$MUTATION_CALLER/outcomes.json" "$output/mutants.out/outcomes.json"
    printf '%s\n' "$MUTATION_MISSED" > "$output/mutants.out/missed.txt"
    if [ -f "$MUTATION_CALLER/exit-status" ]; then
        exit "$(/bin/cat "$MUTATION_CALLER/exit-status")"
    fi
    exit 2
fi
exit 7
"#
        .as_bytes(),
    )
    .expect("write the executable");
    acacia_process_supervisor::write_executable(
        &bin.join("just"),
        r#"#!/bin/bash
printf '%s\n' "$*" >> "$MUTATION_CALLER/just-calls"
case "$1" in
probe::gpu-adapter-any)
    if [ -n "${MUTATION_GPU_PROBE_STATUS-}" ]; then
        printf '%s\n' "${MUTATION_GPU_PROBE_STDERR-probe failed}" >&2
        exit "$MUTATION_GPU_PROBE_STATUS"
    fi
    if [ -n "${MUTATION_GPU_ADAPTER-}" ]; then
        printf 'gpu adapter: %s\n' "$MUTATION_GPU_ADAPTER" >&2
        exit 0
    fi
    printf 'required gpu-adapter capability is unavailable\n' >&2
    exit 77
    ;;
plan)
    printf '%s\n' "$@" > "$MUTATION_CALLER/plan-args"
    printf '%s\n' "$MUTATION_PLAN"
    ;;
check)
    printf '%s\n' "$@" > "$MUTATION_CALLER/check-args"
    if [ -e "$MUTATION_CALLER/target/acacia-dev/feature-coverage.lock" ]; then
        printf 'taken\n' > "$MUTATION_CALLER/snapshot-lock"
    else
        printf 'free\n' > "$MUTATION_CALLER/snapshot-lock"
    fi
    if [ -n "${MUTATION_BREAK_BUILD-}" ]; then
        if [ ! -e "$MUTATION_CALLER/broke" ]; then
            : > "$MUTATION_CALLER/broke"
            /bin/mkdir -p target/mutants
            : > target/mutants/build
        else
            /bin/rm -f target/mutants/build
        fi
    fi
    if [ "$MUTATION_CHECK_STATUS" != 0 ]; then
        printf '%s\n' 'run-steps: 0 passed, 1 failed, 0 timed out, 0 unavailable, '\
'0 not run, 0 left out for other hosts' >&2
        exit "$MUTATION_CHECK_STATUS"
    fi
    if [ -n "${MUTATION_FREE_FOLDER-}" ]; then
        if flock -n -x "$MUTATION_FREE_FOLDER.lock" true; then
            printf 'free' > "$MUTATION_CALLER/lock-in-baseline"
        else
            printf 'held' > "$MUTATION_CALLER/lock-in-baseline"
        fi
        eval "$(/bin/sed -n '/^remove_unheld() {/,/^}/p' "$MUTATION_RUN_STEPS_EXEC")"
        remove_unheld "$MUTATION_FREE_FOLDER" || printf 'run-steps: build folder is held\n'
    fi
    ;;
*) exit 90 ;;
esac
"#
        .as_bytes(),
    )
    .expect("write the executable");
    if fake_scope {
        acacia_process_supervisor::write_executable(
            &bin.join("systemd-run"),
            r#"#!/bin/sh
printf '%s\n' "$@" > "$MUTATION_CALLER/scope-args"
if [ -f "$MUTATION_CALLER/no-scope" ]; then
    echo 'Failed to connect to bus: No medium found' >&2
    exit 1
fi
"#
            .as_bytes(),
        )
        .expect("write the executable");
    }
    let real_path = std::env::var_os("PATH").unwrap();
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(&real_path));
    let mut command = gate_command(root);
    command
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("REAL_CARGO", env!("CARGO"))
        .env("REAL_PATH", real_path)
        .env("MUTATION_CALLER", root.path().canonicalize().unwrap())
        .env("MUTATION_PLAN", plan)
        .env("MUTATION_CHECK_STATUS", baseline_status.to_string())
        .env("MUTATION_MISSED", ORIGINAL)
        .env(
            "MUTATION_RUN_STEPS_EXEC",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/run-steps-exec"),
        )
        .args(["mutants", "--host-tiers", "host", "--cross-tiers", "web"])
        .args(args);
    command
}

/// The command cargo starts each test binary through on Linux, the test and
/// its arguments after it: the gate's runner in a capped systemd scope.
fn runner_program() -> Vec<String> {
    let gate = fs::canonicalize(env!("CARGO_BIN_EXE_acacia-dev-check")).unwrap();
    std::iter::once("systemd-run")
        .chain(SCOPE)
        .chain(["--", gate.to_str().unwrap(), "mutants-runner"])
        .map(str::to_string)
        .collect()
}

/// The arguments that start each test process in a capped systemd scope: on
/// Linux, where the fake `systemd-run` makes one, for the host rustc names.
fn scope_runner() -> Vec<String> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let version = Command::new("rustc").arg("-vV").output().unwrap();
    let version = String::from_utf8(version.stdout).unwrap();
    let host = version.lines().find_map(|line| line.strip_prefix("host: ")).unwrap();
    let program: Vec<_> = runner_program().iter().map(|arg| format!("\"{arg}\"")).collect();
    vec![
        "--cargo-test-arg=--config".to_string(),
        format!("--cargo-test-arg=target.{host}.runner=[{}]", program.join(",")),
    ]
}

#[track_caller]
fn assert_failed_with(context: &str, output: &Output, message: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{context} succeeded: {stderr}");
    assert!(stderr.contains(message), "{context}: expected {message:?} in: {stderr}");
}

#[test]
fn default_diff_skips_a_clean_tree_and_rejects_an_unknown_base() {
    let root = repository();
    let output = run(&root, &[]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "No changes to test.\n");

    let output = run(&root, &["--base", "missing-branch"]);
    assert_failed_with("unknown base", &output, "git merge-base failed");
}

#[test]
fn diff_passes_uncommitted_changes_to_cargo_and_cleans_up_after_failure() {
    let root = repository();
    fs::write(root.path().join("source file.rs"), "fn changed() {}\n").unwrap();
    let output = fake_cargo_run(&root, &["--base", "HEAD"]);
    assert_failed_with("failing cargo mutants", &output, "cargo mutants failed");
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    let diff_path = fs::read_to_string(root.path().join("diff-path")).unwrap();
    let out = root
        .path()
        .canonicalize()
        .unwrap()
        .join("target/mutants/diff/mutation-diff-fixture");
    let mut expected = vec![
        "--in-place".to_string(),
        "--config".to_string(),
        "mutants.toml".to_string(),
        "--output".to_string(),
        out.to_str().unwrap().to_string(),
        "--in-diff".to_string(),
        diff_path.clone(),
        "--package".to_string(),
        "mutation-diff-fixture".to_string(),
        "--no-default-features".to_string(),
        "--baseline".to_string(),
        "skip".to_string(),
        "--timeout".to_string(),
        "120".to_string(),
    ];
    expected.extend(scope_runner());
    expected.extend(["--exclude".to_string(), "unused.rs".to_string()]);
    assert_eq!(args.lines().collect::<Vec<_>>(), expected);
    // The package's gate steps ran first, as in the package scope.
    let baseline = fs::read_to_string(root.path().join("check-args")).unwrap();
    assert_eq!(
        baseline.lines().collect::<Vec<_>>(),
        [
            "check",
            "host",
            "--skip-tier",
            "web",
            "--engine-profile",
            "core",
            "--step",
            "breadth.mutation-diff-fixture",
            "--log-dir",
            out.join("baseline").to_str().unwrap(),
        ]
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("==> Mutating mutation-diff-fixture"));
    assert!(String::from_utf8_lossy(&output.stdout).contains("==> Not compiled on this host, left out: unused.rs"));
    let copied = fs::read_to_string(root.path().join("source-path")).unwrap();
    assert_ne!(Path::new(copied.trim()), root.path());
    assert!(
        Path::new(copied.trim()).starts_with(root.temporary().canonicalize().unwrap()),
        "mutation source {} left the fixture temporary root {}",
        copied.trim(),
        root.temporary().display()
    );
    assert!(
        !Path::new(copied.trim()).exists(),
        "mutation source survived command failure"
    );
    // The host-file check built there before cargo-mutants started.
    let target = fs::read_to_string(root.path().join("target-dir")).unwrap();
    let build = root.path().canonicalize().unwrap().join("target/mutants/build");
    assert_eq!(Path::new(&target), build);
    assert!(!build.exists(), "mutation build survived command failure");
    let diff = fs::read_to_string(root.path().join("received.diff")).unwrap();
    assert!(diff.contains("source file.rs"));
    assert!(diff.contains("+fn changed() {}"));
    let path = fs::read_to_string(root.path().join("diff-path")).unwrap();
    assert!(!Path::new(&path).exists(), "temporary diff survived command failure");
    assert_eq!(
        fs::read_to_string(root.path().join("source file.rs")).unwrap(),
        "fn changed() {}\n"
    );
}

const ORIGINAL: &str = "source file.rs:1:15: replace original with ()";

/// An `outcomes.json` of the fixture with `counts` (caught, missed, timeout,
/// unviable) and each `(name, summary)` mutant, in `source file.rs`, in a
/// function that starts on the mutant's line.
fn report(counts: [u64; 4], mutants: &[(&str, &str)]) -> String {
    let [caught, missed, timeout, unviable] = counts;
    let outcomes: Vec<_> = mutants
        .iter()
        .map(|(name, summary)| {
            let line: u32 = name.split(':').nth(1).unwrap().parse().unwrap();
            let span = serde_json::json!({"start": {"line": line, "column": 1}, "end": {"line": line, "column": 17}});
            serde_json::json!({
                "scenario": {"Mutant": {
                    "name": name,
                    "package": "mutation-diff-fixture",
                    "file": "source file.rs",
                    "function": {"function_name": "original", "return_type": "", "span": span},
                }},
                "summary": summary,
            })
        })
        .collect();
    serde_json::json!({
        "total_mutants": caught + missed + timeout + unviable,
        "caught": caught,
        "missed": missed,
        "timeout": timeout,
        "unviable": unviable,
        "outcomes": outcomes,
    })
    .to_string()
}

#[test]
fn package_only_flags_are_refused_before_starting_tools() {
    let root = Repository::empty();
    for (args, message) in [
        (vec!["diff", "--test-package", "tests"], "--test-package is only valid"),
        (vec!["diff", "--shard", "0/8"], "--shard is only valid"),
    ] {
        let output = run(&root, &args);
        assert_failed_with("package-only flag", &output, message);
    }
}

#[test]
fn base_is_rejected_for_scopes_that_would_ignore_it() {
    let root = Repository::empty();
    for scope in ["render", "sweep"] {
        let output = run(&root, &[scope, "--base", "main"]);
        assert_failed_with(scope, &output, "--base is only valid");
    }
}
