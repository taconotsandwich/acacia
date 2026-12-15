use super::*;

/// A package run of the fixture whose one mutant, `ORIGINAL`, is ledgered
/// and comes to `summary`.
fn ledgered_run(counts: [u64; 4], summary: &str, status: u8) -> (tempfile::TempDir, Output) {
    let root = repository();
    fs::write(
        root.path().join("listed.json"),
        format!(r#"[{{"package":"mutation-diff-fixture","name":"{ORIGINAL}","file":"source file.rs"}}]"#),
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
            "==> Mutation outcomes: 0 caught, 0 missed, 0 timeout, 0 unviable, 0 not compiled, 1 uncounted (1 \
             equivalent, 0 production, 0 gpu, 0 audio-device), score 100.00%; engine profile core (derived, 1 \
             package); gpu tests off (no usable GPU); "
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
        format!(r#"[{{"package":"mutation-diff-fixture","name":"{ORIGINAL}","file":"source file.rs"}}]"#),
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

#[test]
fn gpu_and_audio_device_ledger_entries_follow_per_package_gpu_step_selection() {
    let plan_without_gpu_step = r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}}],"left_out":[]}"#;
    let plan_with_gpu_step = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","tiers":["any"],"kind":"libtest","#,
        r#""group":"mutation-diff-fixture[]","env":{}},"#,
        r#"{"id":"gpu.fixture-pass","tiers":["gpu","host"],"kind":"libtest","#,
        r#""group":"mutation-diff-fixture[]","probe":["gpu-adapter-any"],"#,
        r#""env":{"ACACIA_REQUIRE_GPU":"1","ACACIA_GPU_TEST_ADAPTER":"any"}}],"left_out":[]}"#,
    );
    let run_case = |plan: &str, category: &str, counts: [u64; 4], summary: &str, status: u8, adapter: Option<&str>| {
        let root = repository();
        fs::write(
            root.path().join("listed.json"),
            format!(r#"[{{"package":"mutation-diff-fixture","name":"{ORIGINAL}","file":"source file.rs"}}]"#),
        )
        .unwrap();
        fs::write(
            root.path().join(LEDGER),
            format!("mutation-diff-fixture\t{ORIGINAL}\t{category}\tneeds hardware\n"),
        )
        .unwrap();
        fs::write(
            root.path().join("outcomes.json"),
            report(counts, &[(ORIGINAL, summary)]),
        )
        .unwrap();
        fs::write(root.path().join("exit-status"), status.to_string()).unwrap();
        let mut command = fake_tools_command(root.path(), &["package", "mutation-diff-fixture"], plan, 0, true);
        if let Some(adapter) = adapter {
            command.env("MUTATION_GPU_ADAPTER", adapter);
        }
        let output = command.output().unwrap();
        let run_report: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(
                root.path()
                    .join("target/mutants/mutation-diff-fixture/mutants.out/report.json"),
            )
            .unwrap(),
        )
        .unwrap();
        (output, run_report)
    };

    let adapter = "'AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete";

    // 1. No-GPU host: missed gpu entry is uncounted; caught gpu entry is stale.
    let (output, run_report) = run_case(plan_with_gpu_step, "gpu", [0, 1, 0, 0], "MissedMutant", 2, None);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(&format!("==> Uncounted, gpu (needs hardware): {ORIGINAL}\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains("1 uncounted (0 equivalent, 0 production, 1 gpu, 0 audio-device)"),
        "{stdout}"
    );
    assert!(stdout.contains("gpu tests off (no usable GPU)"), "{stdout}");
    assert_eq!(run_report["gpu_tests"], false);
    assert_eq!(run_report["gpu_status"], "no-host-gpu");
    assert!(run_report["gpu_adapter"].is_null());
    assert_eq!(run_report["gpu_steps"], serde_json::json!([]));
    assert_eq!(run_report["uncounted"]["gpu"], 1);

    let (output, _) = run_case(plan_with_gpu_step, "gpu", [1, 0, 0, 0], "CaughtMutant", 0, None);
    assert_failed_with("caught gpu without gpu", &output, "each entry is wrong or stale");

    // 2. GPU host + package WITH a gpu-tier step: caught passes (not stale); missed counts as missed.
    let (output, run_report) = run_case(
        plan_with_gpu_step,
        "gpu",
        [1, 0, 0, 0],
        "CaughtMutant",
        0,
        Some(adapter),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(&format!(
            "==> GPU tests: on for mutation-diff-fixture ({adapter}; steps: gpu.fixture-pass)\n"
        )),
        "{stdout}"
    );
    assert!(!stdout.contains("==> Uncounted"), "{stdout}");
    assert!(stdout.contains(&format!("gpu tests on {adapter}")), "{stdout}");
    assert_eq!(run_report["gpu_tests"], true);
    assert_eq!(run_report["gpu_status"], "ran");
    assert_eq!(run_report["gpu_adapter"], adapter);
    assert_eq!(run_report["gpu_steps"], serde_json::json!(["gpu.fixture-pass"]));
    assert_eq!(run_report["uncounted"]["gpu"], 0);

    let (output, run_report) = run_case(
        plan_with_gpu_step,
        "gpu",
        [0, 1, 0, 0],
        "MissedMutant",
        2,
        Some(adapter),
    );
    assert_failed_with(
        "missed gpu with gpu step",
        &output,
        &format!("no test noticed 1 of the mutants:\n  {ORIGINAL}"),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("==> Uncounted"), "{stdout}");
    assert!(
        stdout.contains("0 uncounted (0 equivalent, 0 production, 0 gpu, 0 audio-device)"),
        "{stdout}"
    );
    assert_eq!(run_report["gpu_tests"], true);
    assert_eq!(run_report["gpu_status"], "ran");
    assert_eq!(run_report["uncounted"]["gpu"], 0);

    // 3. GPU host + package WITHOUT a gpu-tier step: gpu entries stay uncounted; caught is stale.
    let (output, run_report) = run_case(
        plan_without_gpu_step,
        "gpu",
        [0, 1, 0, 0],
        "MissedMutant",
        2,
        Some(adapter),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains("==> GPU tests: none for mutation-diff-fixture (gpu entries stay uncounted)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("==> Uncounted, gpu (needs hardware): {ORIGINAL}\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains("1 uncounted (0 equivalent, 0 production, 1 gpu, 0 audio-device)"),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "gpu tests off (no gpu-tier step for package; gpu entries uncounted; host {adapter})"
        )),
        "{stdout}"
    );
    assert_eq!(run_report["gpu_tests"], false);
    assert_eq!(run_report["gpu_status"], "no-gpu-step-uncounted");
    assert_eq!(run_report["gpu_adapter"], adapter);
    assert_eq!(run_report["gpu_steps"], serde_json::json!([]));
    assert_eq!(run_report["uncounted"]["gpu"], 1);

    let (output, _) = run_case(
        plan_without_gpu_step,
        "gpu",
        [1, 0, 0, 0],
        "CaughtMutant",
        0,
        Some(adapter),
    );
    assert_failed_with(
        "caught gpu without package gpu step",
        &output,
        "each entry is wrong or stale",
    );

    // 4. audio-device stays uncounted everywhere, even with a package GPU step, and caught is stale.
    let (output, run_report) = run_case(
        plan_with_gpu_step,
        "audio-device",
        [0, 1, 0, 0],
        "MissedMutant",
        2,
        Some(adapter),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(&format!("==> Uncounted, audio-device (needs hardware): {ORIGINAL}\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains("1 uncounted (0 equivalent, 0 production, 0 gpu, 1 audio-device)"),
        "{stdout}"
    );
    assert_eq!(run_report["gpu_tests"], true);
    assert_eq!(run_report["uncounted"]["audio_device"], 1);

    let (output, _) = run_case(
        plan_with_gpu_step,
        "audio-device",
        [1, 0, 0, 0],
        "CaughtMutant",
        0,
        Some(adapter),
    );
    assert_failed_with("caught audio-device with gpu", &output, "each entry is wrong or stale");
}
