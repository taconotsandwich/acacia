use super::*;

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
            "--engine-profile",
            "core",
            "--step",
            "breadth.mutation-diff-fixture",
            "--log-dir",
            out.join("baseline").to_str().unwrap(),
        ]
    );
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

    // A sweep plans every step of the host tiers, not only breadth ones, at
    // the core default.
    let root = repository();
    let output = fake_cargo_run_with_plan(root.path(), &["sweep"], plan, 0);
    assert_failed_with("recorded named sweep", &output, "cargo mutants failed");
    let planned = fs::read_to_string(root.path().join("plan-args")).unwrap();
    assert_eq!(
        planned.lines().collect::<Vec<_>>(),
        [
            "plan",
            "host",
            "--skip-tier",
            "web",
            "--engine-profile",
            "core",
            "--json"
        ]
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
fn diff_scope_tests_with_the_environment_of_the_steps_its_baseline_ran() {
    let root = repository();
    fs::write(root.path().join("source file.rs"), "fn changed() {}\n").unwrap();
    let plan = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","#,
        r#""env":{"MUTATION_FIXTURE":"built by the baseline","CARGO_TARGET_DIR":"/baseline/target"}}],"#,
        r#""left_out":[]}"#,
    );
    let output = fake_cargo_run_with_plan(root.path(), &["--base", "HEAD"], plan, 0);
    assert_failed_with("recorded diff scope", &output, "cargo mutants failed");
    let baseline = fs::read_to_string(root.path().join("check-args")).unwrap();
    assert!(
        baseline.contains("--step\nbreadth.mutation-diff-fixture\n--log-dir"),
        "{baseline}"
    );
    // The steps' own snapshots take the checkout's lock, so the run takes
    // it only after the baseline.
    assert_eq!(fs::read_to_string(root.path().join("snapshot-lock")).unwrap(), "free\n");
    assert_eq!(
        fs::read_to_string(root.path().join("fixture-env")).unwrap(),
        "built by the baseline"
    );
    // The mutated build keeps its own target folder, not the baseline's.
    let target = fs::read_to_string(root.path().join("target-dir")).unwrap();
    let build = root.path().canonicalize().unwrap().join("target/mutants/build");
    assert_eq!(Path::new(&target), build);
}

#[test]
fn a_sweep_keeps_cargo_mutants_own_baseline() {
    let root = repository();
    let output = fake_cargo_run(root.path(), &["sweep"]);
    assert_failed_with("recorded sweep", &output, "cargo mutants failed");
    assert!(!root.path().join("check-args").exists());
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(!args.contains("--baseline"), "{args}");
    assert_eq!(fs::read_to_string(root.path().join("fixture-env")).unwrap(), "unset");
}

#[test]
fn a_red_diff_baseline_stops_its_package_and_names_its_logs() {
    let root = repository();
    fs::write(root.path().join("source file.rs"), "fn changed() {}\n").unwrap();
    let output = fake_cargo_run_with_plan(
        root.path(),
        &["--base", "HEAD"],
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}}],"left_out":[]}"#,
        1,
    );
    assert_failed_with(
        "red diff baseline",
        &output,
        "mutation-diff-fixture: mutation baseline failed with",
    );
    let logs = root
        .path()
        .canonicalize()
        .unwrap()
        .join("target/mutants/diff/mutation-diff-fixture/baseline");
    assert_failed_with(
        "red diff baseline",
        &output,
        &format!(
            "see the run-steps summary above and the step logs in {}",
            logs.display()
        ),
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("run-steps: 0 passed, 1 failed"));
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
fn a_package_whose_copy_cannot_be_prepared_fails_alone() {
    let root = repository();
    let path = root.path();
    fs::write(
        path.join("Cargo.toml"),
        "[package]\nname = 'mutation-diff-fixture'\nversion = '0.1.0'\nedition = '2021'\n\
         [lib]\npath = 'source file.rs'\n[workspace]\nmembers = ['second']\n",
    )
    .unwrap();
    fs::create_dir_all(path.join("second/src")).unwrap();
    fs::write(
        path.join("second/Cargo.toml"),
        "[package]\nname = 'second'\nversion = '0.1.0'\nedition = '2021'\n",
    )
    .unwrap();
    fs::write(path.join("second/src/lib.rs"), "pub fn original() {}\n").unwrap();
    let generated = Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline"])
        .current_dir(path)
        .output()
        .unwrap();
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    git(path, &["add", "."]);
    git(
        path,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "second package",
        ],
    );
    fs::write(path.join("source file.rs"), "fn changed() {}\n").unwrap();
    fs::write(path.join("second/src/lib.rs"), "pub fn changed() {}\n").unwrap();
    fs::write(path.join("outcomes.json"), report([3, 0, 0, 0], &[])).unwrap();
    fs::write(path.join("exit-status"), "0").unwrap();
    let plan = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}},"#,
        r#"{"id":"breadth.second","env":{}}],"left_out":[]}"#
    );
    let mut command = fake_tools_command(path, &["--base", "HEAD"], plan, 0, true);
    command.env("MUTATION_BREAK_BUILD", "1");
    let output = command.output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert_eq!(stderr.matches("remove mutation build").count(), 1, "{stderr}");
    assert!(
        path.join("mutants-args").exists(),
        "no package ran after the one that failed to prepare:\n{stderr}"
    );
}

#[test]
fn breadth_package_keeps_modules_gated_by_its_unprobed_nextest_and_group_only_steps() {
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
            "default = ['render']\n",
            "nav = []\n",
            "render = []\n",
            "bench = []\n",
            "[workspace]\n",
        ),
    )
    .unwrap();
    fs::write(
        root.path().join("source file.rs"),
        "#[cfg(feature = \"nav\")] pub mod nav;\n#[cfg(feature = \"render\")] pub mod render;\n\
         #[cfg(feature = \"bench\")] pub mod bench;\n",
    )
    .unwrap();
    fs::write(root.path().join("nav.rs"), "pub fn nav() -> bool { true }\n").unwrap();
    fs::write(root.path().join("render.rs"), "pub fn render() -> bool { true }\n").unwrap();
    fs::write(root.path().join("bench.rs"), "pub fn bench() -> bool { true }\n").unwrap();
    git(root.path(), &["add", "."]);
    let plan = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","kind":"libtest","#,
        r#""group":"mutation-diff-fixture[nav]","command":["cargo","test","-p","#,
        r#""mutation-diff-fixture","--no-default-features","--features","nav"]},"#,
        r#"{"id":"fixture.render","kind":"nextest","group":"mutation-diff-fixture[default]"},"#,
        r#"{"id":"fixture.bench","kind":"nextest","group":"mutation-diff-fixture[bench] "#,
        r#"target-dir=target/bench"}],"left_out":[]}"#,
    );
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], plan, 0);
    assert_failed_with("recorded nextest-widened package", &output, "cargo mutants failed");
    let args: Vec<_> = fs::read_to_string(root.path().join("mutants-args"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let excluded: Vec<_> = args
        .windows(2)
        .filter(|pair| pair[0] == "--exclude")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(excluded, ["unused.rs"]);
    assert!(
        args.windows(3).any(|window| window
            == [
                "--no-default-features",
                "--features",
                "mutation-diff-fixture/bench,mutation-diff-fixture/default,mutation-diff-fixture/nav"
            ]),
        "{args:?}"
    );
    assert!(!args.iter().any(|arg| arg == "--baseline"), "{args:?}");
    assert!(args.windows(2).any(|window| window == ["--timeout", "120"]), "{args:?}");
}

#[test]
fn union_features_drop_baseline_skip_keep_timeout_and_stop_on_red_unmutated_run() {
    let feature_fixture = || {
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
                "nav = []\n",
                "render = []\n",
                "[workspace]\n",
            ),
        )
        .unwrap();
        fs::write(
            root.path().join("source file.rs"),
            "#[cfg(feature = \"nav\")] pub mod nav;\n#[cfg(feature = \"render\")] pub mod render;\n",
        )
        .unwrap();
        fs::write(root.path().join("nav.rs"), "pub fn nav() -> bool { true }\n").unwrap();
        fs::write(root.path().join("render.rs"), "pub fn render() -> bool { true }\n").unwrap();
        git(root.path(), &["add", "."]);
        root
    };

    // 1. Breadth package widened by an unprobed nextest step: drop `--baseline skip`,
    // keep `--timeout`, and on cargo-mutants exit 4 stop naming the feature set.
    let root = feature_fixture();
    let plan = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","kind":"libtest","#,
        r#""group":"mutation-diff-fixture[nav]","command":["cargo","test","-p","#,
        r#""mutation-diff-fixture","--no-default-features","--features","nav"]},"#,
        r#"{"id":"fixture.render","kind":"nextest","group":"mutation-diff-fixture[render]"}],"left_out":[]}"#,
    );
    fs::write(root.path().join("outcomes.json"), report([0, 0, 0, 0], &[])).unwrap();
    fs::write(root.path().join("exit-status"), "4").unwrap();
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], plan, 0);
    assert_failed_with(
        "unmutated baseline failure names feature set",
        &output,
        "unmutated baseline failed with features \
         `--no-default-features --features mutation-diff-fixture/nav,mutation-diff-fixture/render`",
    );
    let args: Vec<_> = fs::read_to_string(root.path().join("mutants-args"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(!args.iter().any(|arg| arg == "--baseline"), "{args:?}");
    assert!(args.windows(2).any(|window| window == ["--timeout", "120"]), "{args:?}");

    // 2. Named package whose two baseline libtest steps build disjoint features:
    // no single step built the union, so cargo-mutants runs its own baseline.
    let root = feature_fixture();
    let split_plan = concat!(
        r#"{"steps":[{"id":"fast.nav","kind":"libtest","group":"mutation-diff-fixture[nav]"},"#,
        r#"{"id":"fast.render","kind":"libtest","group":"mutation-diff-fixture[render]"}],"left_out":[]}"#,
    );
    fs::write(root.path().join("outcomes.json"), report([0, 0, 0, 0], &[])).unwrap();
    fs::write(root.path().join("exit-status"), "4").unwrap();
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], split_plan, 0);
    assert_failed_with(
        "split named steps unmutated baseline failure",
        &output,
        "mutation-diff-fixture/nav,mutation-diff-fixture/render",
    );
    let args: Vec<_> = fs::read_to_string(root.path().join("mutants-args"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(!args.iter().any(|arg| arg == "--baseline"), "{args:?}");
    assert!(args.windows(2).any(|window| window == ["--timeout", "120"]), "{args:?}");

    // 3. Diff also stops a failing unmutated run naming its package and feature set.
    let root = feature_fixture();
    fs::write(root.path().join("nav.rs"), "pub fn nav() -> bool { false }\n").unwrap();
    fs::write(root.path().join("outcomes.json"), report([0, 0, 0, 0], &[])).unwrap();
    fs::write(root.path().join("exit-status"), "4").unwrap();
    let output = fake_cargo_run_with_plan(root.path(), &["--base", "HEAD"], plan, 0);
    assert_failed_with(
        "diff unmutated baseline failure names package and feature set",
        &output,
        "mutation-diff-fixture: unmutated baseline failed with features \
         `--no-default-features --features mutation-diff-fixture/nav,mutation-diff-fixture/render`",
    );

    // 4. When a single baseline step builds the exact feature set, `--baseline skip` stays on.
    let root = feature_fixture();
    let exact_plan = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","kind":"libtest","#,
        r#""group":"mutation-diff-fixture[nav]","command":["cargo","test","-p","#,
        r#""mutation-diff-fixture","--no-default-features","--features","nav"]},"#,
        r#"{"id":"fixture.nav","kind":"nextest","group":"mutation-diff-fixture[nav]"}],"left_out":[]}"#,
    );
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], exact_plan, 0);
    assert_failed_with("exact match skips baseline", &output, "cargo mutants failed");
    let args: Vec<_> = fs::read_to_string(root.path().join("mutants-args"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(
        args.windows(2).any(|window| window == ["--baseline", "skip"]),
        "{args:?}"
    );
    assert!(args.windows(2).any(|window| window == ["--timeout", "120"]), "{args:?}");
}

#[test]
fn gpu_host_runs_gpu_tier_steps_with_their_features_env_and_fixtures() {
    let setup = || {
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
                "default = []\n",
                "gpu-only = []\n",
                "[workspace]\n",
            ),
        )
        .unwrap();
        fs::write(
            root.path().join("source file.rs"),
            "#[cfg(feature = \"gpu-only\")] pub mod gpu_mod;\nfn original() {}\n",
        )
        .unwrap();
        fs::write(root.path().join("gpu_mod.rs"), "pub fn run() -> bool { true }\n").unwrap();
        git(root.path(), &["add", "."]);
        let folder = root
            .path()
            .canonicalize()
            .unwrap()
            .join("target/acacia-dev/baseline-fixtures");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("artifact"), "gpu fixture").unwrap();
        let plan = format!(
            concat!(
                r#"{{"steps":[{{"id":"breadth.mutation-diff-fixture","tiers":["any"],"kind":"libtest","#,
                r#""group":"mutation-diff-fixture[default]","env":{{}},"#,
                r#""command":["cargo","test","-p","mutation-diff-fixture"]}},"#,
                r#"{{"id":"gpu.fixture-pass","tiers":["gpu","host"],"kind":"libtest","#,
                r#""group":"mutation-diff-fixture[default,gpu-only]","probe":["gpu-adapter-any"],"#,
                r#""env":{{"ACACIA_REQUIRE_GPU":"1","ACACIA_GPU_TEST_ADAPTER":"any","LP_NUM_THREADS":"0","#,
                r#""MUTATION_FIXTURE":"from gpu step"}},"folders":["{0}"],"#,
                r#""list":["cargo","test","--package","mutation-diff-fixture","--features","gpu-only","--no-run"]}}"#,
                r#"],"left_out":[]}}"#,
            ),
            folder.display()
        );
        (root, plan)
    };

    // Without a GPU: only the breadth step runs; GPU features, env and fixtures stay out.
    let (root, plan) = setup();
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], &plan, 0);
    assert_failed_with("without gpu", &output, "cargo mutants failed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("==> GPU tests: off (no usable GPU)\n"), "{stdout}");
    let baseline = fs::read_to_string(root.path().join("check-args")).unwrap();
    assert!(
        baseline.contains("--step\nbreadth.mutation-diff-fixture\n"),
        "{baseline}"
    );
    assert!(!baseline.contains("gpu.fixture-pass"), "{baseline}");
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(!args.contains("gpu-only"), "{args}");
    assert!(args.contains("--exclude\ngpu_mod.rs\n"), "{args}");
    assert_eq!(
        fs::read_to_string(root.path().join("gpu-env")).unwrap(),
        "unset|unset|unset"
    );
    assert_eq!(fs::read_to_string(root.path().join("fixture-env")).unwrap(), "unset");

    // With a GPU: the gpu-tier step joins the baseline, features, env and fixtures.
    let (root, plan) = setup();
    let mut command = fake_tools_command(root.path(), &["package", "mutation-diff-fixture"], &plan, 0, true);
    command.env(
        "MUTATION_GPU_ADAPTER",
        "'AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete",
    );
    let output = command.output().unwrap();
    assert_failed_with("with gpu", &output, "cargo mutants failed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(
            "==> GPU tests: on ('AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete)\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "==> GPU tests: on for mutation-diff-fixture ('AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, \
             driver 109060100, class Discrete; steps: gpu.fixture-pass)\n"
        ),
        "{stdout}"
    );
    let baseline = fs::read_to_string(root.path().join("check-args")).unwrap();
    assert!(
        baseline.contains("--step\nbreadth.mutation-diff-fixture\n--step\ngpu.fixture-pass\n"),
        "{baseline}"
    );
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(
        args.contains("--features\nmutation-diff-fixture/default,mutation-diff-fixture/gpu-only\n"),
        "{args}"
    );
    assert!(!args.contains("--exclude\ngpu_mod.rs\n"), "{args}");
    assert_eq!(fs::read_to_string(root.path().join("gpu-env")).unwrap(), "1|any|0");
    assert_eq!(
        fs::read_to_string(root.path().join("fixture-env")).unwrap(),
        "from gpu step"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("fixture-content")).unwrap(),
        "gpu fixture"
    );

    // A broken GPU probe (exit 1, not 77) stops the run before baseline or mutants.
    let (root, plan) = setup();
    let mut command = fake_tools_command(root.path(), &["package", "mutation-diff-fixture"], &plan, 0, true);
    command.env("MUTATION_GPU_PROBE_STATUS", "1");
    command.env("MUTATION_GPU_PROBE_STDERR", "vulkan loader failed");
    let output = command.output().unwrap();
    assert_failed_with("broken gpu probe", &output, "probe::gpu-adapter-any failed");
    assert!(String::from_utf8_lossy(&output.stderr).contains("vulkan loader failed"));
    assert!(!root.path().join("check-args").exists());
    assert!(!root.path().join("mutants-args").exists());
}
