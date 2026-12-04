use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

const LEDGER: &str = ".config/mutants-uncounted.tsv";
const SAMPLES: &str = ".config/mutants-samples.tsv";

fn repository() -> tempfile::TempDir {
    let root = tempfile::Builder::new()
        .prefix("mutation workspace ")
        .tempdir()
        .unwrap();
    fs::write(
        root.path().join("Cargo.toml"),
        concat!(
            "[package]\n",
            "name = 'mutation-diff-fixture'\n",
            "version = '0.1.0'\n",
            "edition = '2021'\n",
            "[lib]\n",
            "path = 'source file.rs'\n",
            "[workspace]\n",
        ),
    )
    .unwrap();
    fs::write(root.path().join("mutants.toml"), "gitignore = true\n").unwrap();
    fs::create_dir(root.path().join(".config")).unwrap();
    fs::write(root.path().join(LEDGER), "# package\tmutant\tcategory\treason\n").unwrap();
    fs::write(root.path().join(SAMPLES), "# package\tshards\n").unwrap();
    fs::write(root.path().join("source file.rs"), "fn original() {}\n").unwrap();
    fs::write(root.path().join("unused.rs"), "pub fn unused() {}\n").unwrap();
    let output = Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline"])
        .current_dir(root.path())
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

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_acacia-dev-check"))
        .current_dir(root)
        .args(["mutants", "--host-tiers", "host", "--cross-tiers", "web"])
        .args(args)
        .output()
        .unwrap()
}

fn fake_cargo_run(root: &Path, args: &[&str]) -> Output {
    fake_cargo_run_with_plan(
        root,
        args,
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}}],"left_out":[]}"#,
        0,
    )
}

fn fake_cargo_run_with_plan(root: &Path, args: &[&str], plan: &str, baseline_status: i32) -> Output {
    let bin = root.join("tools");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("cargo-mutants"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::write(
        bin.join("cargo"),
        r#"#!/bin/sh
case "$1" in
metadata|check|test) exec "$REAL_CARGO" "$@" --offline ;;
mutants) shift ;;
*) exit 90 ;;
esac
for arg in "$@"; do
    if [ "$arg" = --list ]; then
        printf '%s\n' "$@" > "$MUTATION_CALLER/list-args"
        exec /bin/cat "$MUTATION_CALLER/listed.json"
    fi
done
printf '%s\n' "$@" > "$MUTATION_CALLER/mutants-args"
pwd -P > "$MUTATION_CALLER/source-path"
printf '%s' "$CARGO_TARGET_DIR" > "$MUTATION_CALLER/target-dir"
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
"#,
    )
    .unwrap();
    fs::write(
        bin.join("just"),
        r#"#!/bin/sh
case "$1" in
plan)
    printf '%s\n' "$@" > "$MUTATION_CALLER/plan-args"
    printf '%s\n' "$MUTATION_PLAN"
    ;;
check)
    printf '%s\n' "$@" > "$MUTATION_CALLER/check-args"
    if [ "$MUTATION_CHECK_STATUS" != 0 ]; then
        printf '%s\n' 'run-steps: 0 passed, 1 failed, 0 timed out, 0 unavailable, '\
'0 not run, 0 left out for other hosts' >&2
    fi
    exit "$MUTATION_CHECK_STATUS"
    ;;
*) exit 90 ;;
esac
"#,
    )
    .unwrap();
    fs::write(
        bin.join("systemd-run"),
        r#"#!/bin/sh
printf '%s\n' "$@" > "$MUTATION_CALLER/scope-args"
if [ -f "$MUTATION_CALLER/no-scope" ]; then
    echo 'Failed to connect to bus: No medium found' >&2
    exit 1
fi
"#,
    )
    .unwrap();
    for name in ["cargo", "cargo-mutants", "just", "systemd-run"] {
        fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    Command::new(env!("CARGO_BIN_EXE_acacia-dev-check"))
        .current_dir(root)
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("REAL_CARGO", env!("CARGO"))
        .env("MUTATION_CALLER", root.canonicalize().unwrap())
        .env("MUTATION_PLAN", plan)
        .env("MUTATION_CHECK_STATUS", baseline_status.to_string())
        .env("MUTATION_MISSED", ORIGINAL)
        .args(["mutants", "--host-tiers", "host", "--cross-tiers", "web"])
        .args(args)
        .output()
        .unwrap()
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
    vec![
        "--cargo-test-arg=--config".to_string(),
        format!(
            concat!(
                r#"--cargo-test-arg=target.{}.runner=["systemd-run","--user","--scope","--quiet","--collect","#,
                r#""-p","MemoryMax=8G","-p","MemorySwapMax=0","--"]"#
            ),
            host
        ),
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
    let output = run(root.path(), &[]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "No changes to test.\n");

    let output = run(root.path(), &["--base", "missing-branch"]);
    assert_failed_with("unknown base", &output, "git merge-base failed");
}

#[test]
fn diff_passes_uncommitted_changes_to_cargo_and_cleans_up_after_failure() {
    let root = repository();
    fs::write(root.path().join("source file.rs"), "fn changed() {}\n").unwrap();
    let output = fake_cargo_run(root.path(), &["--base", "HEAD"]);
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
    ];
    expected.extend(scope_runner());
    expected.extend(["--exclude".to_string(), "unused.rs".to_string()]);
    assert_eq!(args.lines().collect::<Vec<_>>(), expected);
    assert!(String::from_utf8_lossy(&output.stdout).contains("==> Mutating mutation-diff-fixture"));
    assert!(String::from_utf8_lossy(&output.stdout).contains("==> Not compiled on this host, left out: unused.rs"));
    let copied = fs::read_to_string(root.path().join("source-path")).unwrap();
    assert_ne!(Path::new(copied.trim()), root.path());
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

#[test]
fn host_compilation_excludes_the_other_platform_module_but_keeps_the_host_module() {
    let root = repository();
    let other_os = if cfg!(target_os = "windows") {
        "macos"
    } else {
        "windows"
    };
    fs::write(
        root.path().join("source file.rs"),
        format!(
            "#[cfg(target_os = \"{other_os}\")] mod other;\n\
             #[cfg(not(target_os = \"{other_os}\"))] mod host;\n"
        ),
    )
    .unwrap();
    fs::write(root.path().join("other.rs"), "pub fn other() {}\n").unwrap();
    fs::write(root.path().join("host.rs"), "pub fn host() {}\n").unwrap();
    git(root.path(), &["add", "."]);
    let output = fake_cargo_run(root.path(), &["sweep"]);
    assert_failed_with("recorded host scope", &output, "cargo mutants failed");
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    let excluded: Vec<_> = args
        .lines()
        .collect::<Vec<_>>()
        .windows(2)
        .filter(|pair| pair[0] == "--exclude")
        .map(|pair| pair[1])
        .collect();
    assert_eq!(excluded, ["other.rs", "unused.rs"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("==> Not compiled on this host, left out: other.rs"));
    assert!(!stdout.contains("left out: host.rs"));
}

/// A package run of the fixture with a module behind feature `gated`, whose
/// one breadth step runs `step`; returns the files left out and the
/// arguments cargo-mutants got.
fn gated_run(step: &str) -> (Vec<String>, Vec<String>) {
    let root = repository();
    fs::write(
        root.path().join("Cargo.toml"),
        concat!(
            "[package]\n",
            "name = 'mutation-diff-fixture'\n",
            "version = '0.1.0'\n",
            "edition = '2021'\n",
            "[lib]\n",
            "path = 'source file.rs'\n",
            "[features]\n",
            "default = ['plain']\n",
            "plain = []\n",
            "gated = []\n",
            "[workspace]\n",
        ),
    )
    .unwrap();
    fs::write(
        root.path().join("source file.rs"),
        "#[cfg(feature = \"gated\")] mod gated;\n",
    )
    .unwrap();
    fs::write(root.path().join("gated.rs"), "pub fn gated() -> bool { true }\n").unwrap();
    git(root.path(), &["add", "."]);
    let plan = format!(r#"{{"steps":[{{"id":"breadth.mutation-diff-fixture","command":{step}}}],"left_out":[]}}"#);
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], &plan, 0);
    assert_failed_with("recorded gated package", &output, "cargo mutants failed");
    let args: Vec<_> = fs::read_to_string(root.path().join("mutants-args"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let excluded = args
        .windows(2)
        .filter(|pair| pair[0] == "--exclude")
        .map(|pair| pair[1].clone())
        .collect();
    (excluded, args)
}

#[test]
fn a_package_is_mutated_with_every_feature_its_breadth_steps_turn_on() {
    let (excluded, args) = gated_run(r#"["cargo","test","-p","mutation-diff-fixture","--features","gated"]"#);
    assert_eq!(excluded, ["unused.rs"]);
    assert!(
        args.windows(3).any(|window| window
            == [
                "--no-default-features",
                "--features",
                "mutation-diff-fixture/default,mutation-diff-fixture/gated"
            ]),
        "{args:?}"
    );

    // Without the feature the module is not compiled, so it is left out.
    let (excluded, args) = gated_run(r#"["cargo","test","-p","mutation-diff-fixture"]"#);
    assert_eq!(excluded, ["gated.rs", "unused.rs"]);
    assert!(
        args.windows(3)
            .any(|window| window == ["--no-default-features", "--features", "mutation-diff-fixture/default"]),
        "{args:?}"
    );
}

#[test]
fn package_scope_runs_the_gated_baseline_before_cargo_mutants() {
    let root = repository();
    let output = fake_cargo_run(
        root.path(),
        &[
            "package",
            "mutation-diff-fixture",
            "--test-package",
            "mutation-diff-fixture",
            "--shard",
            "0/8",
        ],
    );
    assert_failed_with("recorded package scope", &output, "cargo mutants failed");
    let out = root
        .path()
        .canonicalize()
        .unwrap()
        .join("target/mutants/mutation-diff-fixture-0-of-8");
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    let mut expected: Vec<String> = [
        "--in-place",
        "--config",
        "mutants.toml",
        "--output",
        out.to_str().unwrap(),
        "--package",
        "mutation-diff-fixture",
        "--test-package",
        "mutation-diff-fixture",
        "--no-default-features",
        "--shard",
        "0/8",
        "--sharding",
        "round-robin",
        "--baseline",
        "skip",
        "--timeout",
        "120",
    ]
    .map(str::to_string)
    .into();
    expected.extend(scope_runner());
    expected.extend(["--exclude".to_string(), "unused.rs".to_string()]);
    assert_eq!(args.lines().collect::<Vec<_>>(), expected);
    let baseline = fs::read_to_string(root.path().join("check-args")).unwrap();
    assert_eq!(
        baseline.lines().collect::<Vec<_>>(),
        [
            "check",
            "host",
            "--skip-tier",
            "web",
            "--step",
            "breadth.mutation-diff-fixture",
            "--log-dir",
            out.join("baseline").to_str().unwrap(),
        ]
    );
}

const SCOPE: [&str; 8] = [
    "--user",
    "--scope",
    "--quiet",
    "--collect",
    "-p",
    "MemoryMax=8G",
    "-p",
    "MemorySwapMax=0",
];

#[test]
fn each_test_process_runs_in_a_capped_scope_probed_once_before_the_baseline() {
    for scope in [&["package", "mutation-diff-fixture"][..], &["sweep"]] {
        let root = repository();
        let output = fake_cargo_run(root.path(), scope);
        assert_failed_with(scope[0], &output, "cargo mutants failed");
        let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if cfg!(target_os = "linux") {
            let runner = scope_runner();
            assert!(
                args.lines()
                    .collect::<Vec<_>>()
                    .windows(runner.len())
                    .any(|window| window == runner),
                "{args}"
            );
            let probe = fs::read_to_string(root.path().join("scope-args")).unwrap();
            let mut expected = SCOPE.to_vec();
            expected.extend(["--", "true"]);
            assert_eq!(probe.lines().collect::<Vec<_>>(), expected);
            assert!(
                stdout.contains(&format!(
                    "==> Each test process runs in a systemd user scope: {}\n",
                    SCOPE.join(" ")
                )),
                "{stdout}"
            );
        } else {
            assert!(!root.path().join("scope-args").exists());
            assert!(!args.contains("systemd-run"), "{args}");
            assert!(!stdout.contains("systemd"), "{stdout}");
        }
    }
}

#[test]
fn without_a_scope_a_run_is_bounded_by_its_cgroup_or_stops_before_its_baseline() {
    let root = repository();
    fs::write(root.path().join("no-scope"), "").unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !cfg!(target_os = "linux") {
        assert!(!root.path().join("scope-args").exists());
        assert!(!stdout.contains("systemd"), "{stdout}");
        return;
    }
    assert!(root.path().join("scope-args").is_file(), "no scope was probed");
    // The limit of the cgroup this test, and so the run it starts, is in.
    let limit = fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()
        .and_then(|limit| limit.trim().parse::<u64>().ok());
    match limit {
        Some(bytes) => {
            assert_failed_with("bounded by its cgroup", &output, "cargo mutants failed");
            assert!(
                stdout.contains(&format!(
                    "==> No systemd user scope for test processes; this run is bounded by its cgroup's memory \
                     limit, {} MiB\n",
                    bytes / 1_048_576
                )),
                "{stdout}"
            );
            let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
            assert!(!args.contains("systemd-run"), "{args}");
        }
        None => {
            assert_failed_with(
                "unbounded",
                &output,
                "cannot bound the memory of mutation test processes: `systemd-run --user --scope --quiet --collect \
                 -p MemoryMax=8G -p MemorySwapMax=0` failed (Failed to connect to bus: No medium found), and \
                 /sys/fs/cgroup/memory.max sets no limit",
            );
            assert!(!root.path().join("check-args").exists(), "the baseline ran unbounded");
            assert!(!root.path().join("mutants-args").exists());
        }
    }
}

#[test]
fn variant_only_package_runs_its_variant_steps_as_the_baseline() {
    let root = repository();
    let plan = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture.device","env":{}},"#,
        r#"{"id":"breadth.mutation-diff-fixture.full","env":{}},"#,
        r#"{"id":"breadth.mutation-diff-fixture-other","env":{}}],"left_out":[]}"#,
    );
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], plan, 0);
    assert_failed_with("recorded variant package", &output, "cargo mutants failed");
    let baseline = fs::read_to_string(root.path().join("check-args")).unwrap();
    let steps: Vec<_> = baseline
        .lines()
        .collect::<Vec<_>>()
        .windows(2)
        .filter(|pair| pair[0] == "--step")
        .map(|pair| pair[1].to_string())
        .collect();
    assert_eq!(
        steps,
        [
            "breadth.mutation-diff-fixture.device",
            "breadth.mutation-diff-fixture.full"
        ]
    );
}

#[test]
fn a_package_without_a_breadth_step_runs_its_own_test_steps_as_the_baseline() {
    let root = repository();
    let plan = concat!(
        r#"{"steps":[{"id":"fast.fixture-tests","kind":"libtest","env":{},"#,
        r#""group":"mutation-diff-fixture[] target-dir=target/fixture","#,
        r#""list":["cargo","test","--package","mutation-diff-fixture","--no-default-features","--no-run"]},"#,
        r#"{"id":"fast.fixture-docs","kind":null,"group":"mutation-diff-fixture[]"}],"left_out":[]}"#,
    );
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], plan, 0);
    assert_failed_with("recorded named package", &output, "cargo mutants failed");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(
            "==> No breadth verifier step, tested through its own steps: mutation-diff-fixture (fast.fixture-tests)\n"
        ),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let baseline = fs::read_to_string(root.path().join("check-args")).unwrap();
    assert!(baseline.contains("--step\nfast.fixture-tests\n--log-dir"), "{baseline}");
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(args.contains("--no-default-features\n"), "{args}");
    assert!(!args.contains("--features"), "{args}");

    // A sweep plans every step of the host tiers, not only breadth ones.
    let root = repository();
    let output = fake_cargo_run_with_plan(root.path(), &["sweep"], plan, 0);
    assert_failed_with("recorded named sweep", &output, "cargo mutants failed");
    let planned = fs::read_to_string(root.path().join("plan-args")).unwrap();
    assert_eq!(
        planned.lines().collect::<Vec<_>>(),
        ["plan", "host", "--skip-tier", "web", "--json"]
    );

    let root = repository();
    let plan = r#"{"steps":[{"id":"fast.fixture-docs","kind":null,"group":"mutation-diff-fixture[]"}],"left_out":[]}"#;
    let output = fake_cargo_run_with_plan(root.path(), &["sweep"], plan, 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(
        stdout.contains("==> No breadth or single-package test step, left out: mutation-diff-fixture\n"),
        "{stdout}"
    );
    assert!(stdout.contains("No host-runnable packages to test."), "{stdout}");
}

const ORIGINAL: &str = "source file.rs:1:15: replace original with ()";

/// An `outcomes.json` of the fixture with `counts` (caught, missed, timeout,
/// unviable) and each `(name, summary)` mutant.
fn report(counts: [u64; 4], mutants: &[(&str, &str)]) -> String {
    let [caught, missed, timeout, unviable] = counts;
    let outcomes: Vec<_> = mutants
        .iter()
        .map(|(name, summary)| {
            serde_json::json!({
                "scenario": {"Mutant": {"name": name, "package": "mutation-diff-fixture"}},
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

/// A package run of the fixture whose one mutant, `ORIGINAL`, is ledgered
/// and comes to `summary`.
fn ledgered_run(counts: [u64; 4], summary: &str, status: u8) -> (tempfile::TempDir, Output) {
    let root = repository();
    fs::write(
        root.path().join("listed.json"),
        format!(r#"[{{"package":"mutation-diff-fixture","name":"{ORIGINAL}"}}]"#),
    )
    .unwrap();
    fs::write(
        root.path().join(LEDGER),
        format!("mutation-diff-fixture\t{ORIGINAL}\tequivalent\tno caller observes it\n"),
    )
    .unwrap();
    fs::write(
        root.path().join("outcomes.json"),
        report(counts, &[(ORIGINAL, summary)]),
    )
    .unwrap();
    fs::write(root.path().join("exit-status"), status.to_string()).unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    (root, output)
}

#[test]
fn a_ledgered_mutant_runs_and_its_miss_is_left_out_of_the_score() {
    let (root, output) = ledgered_run([0, 1, 0, 0], "MissedMutant", 2);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let listing = fs::read_to_string(root.path().join("list-args")).unwrap();
    assert_eq!(
        listing.lines().collect::<Vec<_>>(),
        [
            "--config",
            "mutants.toml",
            "--list",
            "--json",
            "--package",
            "mutation-diff-fixture"
        ]
    );
    // Nothing is left out of the run, so the shards stay as they are.
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(!args.contains("--exclude-re"), "{args}");
    assert!(
        stdout.contains(&format!(
            "==> Uncounted, equivalent (no caller observes it): {ORIGINAL}\n"
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "==> Mutation outcomes: 0 caught, 0 missed, 0 timeout, 0 unviable, 1 uncounted (1 equivalent, 0 \
             production, 0 device), score 100.00%"
        ),
        "{stdout}"
    );
}

#[test]
fn a_ledgered_mutant_the_tests_catch_fails_the_run_naming_its_entry() {
    for (counts, summary, status, outcome) in [
        ([1, 0, 0, 0], "CaughtMutant", 0, "caught"),
        ([0, 0, 1, 0], "Timeout", 3, "timed out"),
    ] {
        let (_root, output) = ledgered_run(counts, summary, status);
        assert_failed_with(
            summary,
            &output,
            &format!(
                "tests caught mutants .config/mutants-uncounted.tsv leaves uncounted; each entry is wrong or \
                 stale:\n  mutation-diff-fixture\t{ORIGINAL} ({outcome})"
            ),
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("0 missed"), "{stdout}");
        assert!(!stdout.contains("==> Uncounted"), "{stdout}");
    }
}

#[test]
fn a_stale_or_malformed_ledger_stops_the_run_before_its_baseline() {
    let root = repository();
    fs::write(
        root.path().join("listed.json"),
        format!(r#"[{{"package":"mutation-diff-fixture","name":"{ORIGINAL}"}}]"#),
    )
    .unwrap();
    let moved = ORIGINAL.replace(":1:", ":2:");
    fs::write(
        root.path().join(LEDGER),
        format!("mutation-diff-fixture\t{moved}\tequivalent\tno caller observes it\n"),
    )
    .unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    assert_failed_with("stale ledger", &output, "names mutants their packages no longer have");
    assert!(String::from_utf8_lossy(&output.stderr).contains(&format!("mutation-diff-fixture\t{moved}")));
    assert!(!root.path().join("check-args").exists());
    assert!(!root.path().join("mutants-args").exists());

    fs::write(
        root.path().join(LEDGER),
        format!("mutation-diff-fixture\t{ORIGINAL}\tno caller observes it\n"),
    )
    .unwrap();
    let output = run(root.path(), &[]);
    assert_failed_with(
        "malformed ledger",
        &output,
        ".config/mutants-uncounted.tsv: line 1: expected a package, a mutant, a category and a reason",
    );
    fs::write(
        root.path().join(LEDGER),
        format!("mutation-diff-fixture\t{ORIGINAL}\tslow\tno caller observes it\n"),
    )
    .unwrap();
    let output = run(root.path(), &[]);
    assert_failed_with(
        "unknown category",
        &output,
        ".config/mutants-uncounted.tsv: line 1: unknown category `slow`",
    );
}

#[test]
fn a_package_runs_on_its_sample_unless_a_shard_is_asked_for() {
    let root = repository();
    fs::write(root.path().join(SAMPLES), "mutation-diff-fixture\t4\n").unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    assert_failed_with("sampled package", &output, "cargo mutants failed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("==> The sample of mutation-diff-fixture: shard 0/4, from .config/mutants-samples.tsv\n"),
        "{stdout}"
    );
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(args.contains("--shard\n0/4\n--sharding\nround-robin\n"), "{args}");
    let baseline = fs::read_to_string(root.path().join("check-args")).unwrap();
    assert!(
        baseline.contains("target/mutants/mutation-diff-fixture-0-of-4/baseline"),
        "{baseline}"
    );

    let root = repository();
    fs::write(root.path().join(SAMPLES), "mutation-diff-fixture\t4\n").unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture", "--shard", "1/2"]);
    assert_failed_with("asked shard", &output, "cargo mutants failed");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("The sample of"));
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(args.contains("--shard\n1/2\n"), "{args}");
}

#[test]
fn a_stale_or_malformed_sample_stops_the_run_before_its_baseline() {
    let root = repository();
    fs::write(root.path().join(SAMPLES), "gone\t4\nmutation-diff-fixture\t4\n").unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    assert_failed_with(
        "stale sample",
        &output,
        ".config/mutants-samples.tsv names packages the workspace does not have:\n  gone",
    );
    assert!(!root.path().join("check-args").exists());
    assert!(!root.path().join("mutants-args").exists());

    fs::write(root.path().join(SAMPLES), "mutation-diff-fixture\t4\t76\n").unwrap();
    let output = run(root.path(), &[]);
    assert_failed_with(
        "malformed sample",
        &output,
        ".config/mutants-samples.tsv: line 1: expected a package and a shard count",
    );
}

/// A package run where cargo-mutants exits `status` with `outcomes`.
fn reported_run(outcomes: &str, status: u8) -> (tempfile::TempDir, Output) {
    let root = repository();
    fs::write(root.path().join("outcomes.json"), outcomes).unwrap();
    fs::write(root.path().join("exit-status"), status.to_string()).unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    (root, output)
}

#[test]
fn a_run_fails_on_a_missed_mutant_but_not_on_a_timed_out_one() {
    // cargo-mutants exits 3 when a mutant timed out, missed ones or not.
    let (_root, output) = reported_run(&report([3, 0, 1, 0], &[]), 3);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(
            "==> Mutation outcomes: 3 caught, 0 missed, 1 timeout, 0 unviable, 0 uncounted (0 equivalent, 0 \
             production, 0 device), score 100.00%"
        ),
        "{stdout}"
    );

    for status in [2, 3] {
        let (_root, output) = reported_run(
            &report(
                [2, 1, 1, 0],
                &[
                    (ORIGINAL, "MissedMutant"),
                    ("source file.rs:1:1: other", "CaughtMutant"),
                ],
            ),
            status,
        );
        assert_failed_with(
            "a missed mutant",
            &output,
            &format!("no test noticed 1 of the mutants:\n  {ORIGINAL}"),
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("score 75.00%"));
    }
}

#[test]
fn render_passes_only_when_its_tests_catch_every_counted_mutant() {
    let plan = r#"{"steps":[{"id":"breadth.acacia-render","env":{}}],"left_out":[]}"#;
    let root = repository();
    fs::write(root.path().join("outcomes.json"), report([3, 0, 1, 0], &[])).unwrap();
    fs::write(root.path().join("exit-status"), "3").unwrap();
    let output = fake_cargo_run_with_plan(root.path(), &["render"], plan, 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains("==> Mutation outcomes: 3 caught, 0 missed, 1 timeout, 0 unviable, 0 uncounted"),
        "{stdout}"
    );
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(args.contains("--package\nacacia-render\n"), "{args}");

    // Nine of ten caught is not enough.
    let root = repository();
    fs::write(
        root.path().join("outcomes.json"),
        report([9, 1, 0, 0], &[(ORIGINAL, "MissedMutant")]),
    )
    .unwrap();
    fs::write(root.path().join("exit-status"), "2").unwrap();
    let output = fake_cargo_run_with_plan(root.path(), &["render"], plan, 0);
    assert_failed_with(
        "render with a missed mutant",
        &output,
        &format!("no test noticed 1 of the mutants:\n  {ORIGINAL}"),
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("score 90.00%"));
}

#[test]
fn a_diff_whose_lines_hold_no_mutant_passes_and_never_reads_an_earlier_report() {
    let root = repository();
    fs::write(root.path().join("source file.rs"), "// no mutant\nfn original() {}\n").unwrap();
    fs::write(root.path().join("no-mutants"), "").unwrap();
    let earlier = root
        .path()
        .join("target/mutants/diff/mutation-diff-fixture/mutants.out");
    fs::create_dir_all(&earlier).unwrap();
    fs::write(
        earlier.join("outcomes.json"),
        r#"{"total_mutants":1,"missed":1,"caught":0,"timeout":0,"unviable":0}"#,
    )
    .unwrap();
    let output = fake_cargo_run(root.path(), &["--base", "HEAD"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("==> No mutants in the changed lines."), "{stdout}");
    assert!(!stdout.contains("Mutation outcomes"), "{stdout}");
    assert!(!earlier.exists());
    assert!(
        root.path()
            .join("target/mutants/diff/mutation-diff-fixture/mutants.out.old/outcomes.json")
            .is_file()
    );
}

#[test]
fn a_package_or_sweep_that_finds_no_mutant_fails_as_inert() {
    for scope in [&["package", "mutation-diff-fixture"][..], &["sweep"]] {
        let root = repository();
        fs::write(root.path().join("no-mutants"), "").unwrap();
        let output = fake_cargo_run(root.path(), scope);
        assert_failed_with(
            scope[0],
            &output,
            "cargo mutants found no mutants to test in mutation-diff-fixture; an empty scope means the gate is inert",
        );
    }
}

#[test]
fn left_out_test_package_stops_before_baseline_or_cargo_mutants() {
    let root = repository();
    let plan = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}}],"#,
        r#""left_out":[{"id":"breadth.helper","missing_hosts":["windows"]}]}"#,
    );
    let output = fake_cargo_run_with_plan(
        root.path(),
        &["package", "mutation-diff-fixture", "--test-package", "helper"],
        plan,
        0,
    );
    assert_failed_with("left-out test package", &output, "needs hosts: windows");
    assert!(!root.path().join("check-args").exists());
    assert!(!root.path().join("mutants-args").exists());
}

#[test]
fn red_baseline_stops_before_cargo_mutants() {
    let root = repository();
    let output = fake_cargo_run_with_plan(
        root.path(),
        &["package", "mutation-diff-fixture"],
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}}],"left_out":[]}"#,
        1,
    );
    assert_failed_with("red baseline", &output, "mutation baseline failed");
    assert!(String::from_utf8_lossy(&output.stderr).contains("run-steps: 0 passed, 1 failed"));
    assert!(!root.path().join("mutants-args").exists());
}

#[test]
fn package_only_flags_are_refused_before_starting_tools() {
    let root = tempfile::tempdir().unwrap();
    for (args, message) in [
        (vec!["diff", "--test-package", "tests"], "--test-package is only valid"),
        (vec!["diff", "--shard", "0/8"], "--shard is only valid"),
    ] {
        let output = run(root.path(), &args);
        assert_failed_with("package-only flag", &output, message);
    }
}

#[test]
fn base_is_rejected_for_scopes_that_would_ignore_it() {
    let root = tempfile::tempdir().unwrap();
    for scope in ["render", "sweep"] {
        let output = run(root.path(), &[scope, "--base", "main"]);
        assert_failed_with(scope, &output, "--base is only valid");
    }
}
