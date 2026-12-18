use super::*;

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
    let (root, output) = reported_run(&report([3, 0, 1, 0], &[]), 3);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(
            "==> Mutation outcomes: 3 caught, 0 missed, 1 timeout, 0 unviable, 0 not compiled, 0 uncounted (0 \
             equivalent, 0 production, 0 gpu, 0 audio-device), score 100.00%; engine profile core (default, 1 \
             package); gpu tests off (no usable GPU); "
        ),
        "{stdout}"
    );
    let run_report: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(
            root.path()
                .join("target/mutants/mutation-diff-fixture/mutants.out/report.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(run_report["gpu_tests"], false);
    assert_eq!(run_report["gpu_status"], "no-host-gpu");
    assert!(run_report["gpu_adapter"].is_null());
    assert_eq!(run_report["gpu_steps"], serde_json::json!([]));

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
    let root = repository_of("acacia-render");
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
        stdout.contains("==> Mutation outcomes: 3 caught, 0 missed, 1 timeout, 0 unviable, 0 not compiled"),
        "{stdout}"
    );
    let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
    assert!(args.contains("--package\nacacia-render\n"), "{args}");

    // Nine of ten caught is not enough.
    let root = repository_of("acacia-render");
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
fn a_missed_mutant_whose_function_the_run_never_compiles_is_not_counted() {
    let root = repository();
    fs::write(
        root.path().join("source file.rs"),
        "#[cfg(any())]\nfn gone() {}\nfn original() {}\n",
    )
    .unwrap();
    let gone = "source file.rs:2:11: replace gone with ()";
    fs::write(
        root.path().join("outcomes.json"),
        report(
            [1, 1, 0, 0],
            &[
                (gone, "MissedMutant"),
                ("source file.rs:3:15: replace original with ()", "CaughtMutant"),
            ],
        ),
    )
    .unwrap();
    fs::write(root.path().join("exit-status"), "2").unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(&format!("==> Not compiled by the run's build, not counted: {gone}\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "==> Mutation outcomes: 1 caught, 0 missed, 0 timeout, 0 unviable, 1 not compiled, 0 uncounted (0 \
             equivalent, 0 production, 0 gpu, 0 audio-device), score 100.00%"
        ),
        "{stdout}"
    );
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
fn a_diff_whose_mutants_are_all_unviable_passes_but_a_package_or_sweep_fails_as_inert() {
    let unviable = "source file.rs:1:21: replace changed -> u8 with Default::default()";
    let all_unviable = |root: &Path| {
        fs::write(root.join("source file.rs"), "fn changed() -> u8 { 1 }\n").unwrap();
        fs::write(
            root.join("outcomes.json"),
            report([0, 0, 0, 1], &[(unviable, "Unviable")]),
        )
        .unwrap();
        fs::write(root.join("exit-status"), "0").unwrap();
    };

    let root = repository();
    all_unviable(root.path());
    let output = fake_cargo_run(root.path(), &["--base", "HEAD"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains("==> Every mutant failed to build (1 unviable).\n==> No mutants in the changed lines.\n"),
        "{stdout}"
    );
    assert!(!stdout.contains("Mutation outcomes"), "{stdout}");

    for scope in [&["package", "mutation-diff-fixture"][..], &["sweep"]] {
        let root = repository();
        all_unviable(root.path());
        let output = fake_cargo_run(root.path(), scope);
        assert_failed_with(
            scope[0],
            &output,
            "mutation report has no caught, missed, or timed-out mutants; an empty score denominator means the \
             gate is inert",
        );
    }
}

#[test]
fn attribute_led_functions_are_counted_only_when_compiled() {
    let root = repository();
    fs::write(
        root.path().join("source file.rs"),
        "#[inline]\n/// Kept.\n#[allow(\n    dead_code\n)]\npub(crate) const unsafe fn original() {}\n\
         #[cfg(any())]\n/** Gone. */\n#[doc(hidden)]\nfn gone() {}\n",
    )
    .unwrap();
    let kept = "source file.rs:1:1: replace original with ()";
    let gone = "source file.rs:7:1: replace gone with ()";
    fs::write(
        root.path().join("outcomes.json"),
        report([0, 2, 0, 0], &[(kept, "MissedMutant"), (gone, "MissedMutant")]),
    )
    .unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    assert_failed_with(
        "compiled attribute-led function",
        &output,
        &format!("no test noticed 1 of the mutants:\n  {kept}"),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("==> Not compiled by the run's build, not counted: {gone}\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains("==> Mutation outcomes: 0 caught, 1 missed, 0 timeout, 0 unviable, 1 not compiled"),
        "{stdout}"
    );
}

#[test]
fn a_missed_constant_without_a_function_is_printed_and_stays_counted() {
    for include_function in [false, true] {
        let root = repository();
        fs::write(
            root.path().join("source file.rs"),
            "pub const VALUE: u32 = 1;\n#[cfg(any())]\nfn gone() {}\n",
        )
        .unwrap();
        let constant = "source file.rs:1:23: replace 1 with 0";
        let gone = "source file.rs:2:1: replace gone with ()";
        let mut mutants = vec![(constant, "MissedMutant")];
        if include_function {
            mutants.push((gone, "MissedMutant"));
        }
        let mut outcomes: serde_json::Value =
            serde_json::from_str(&report([0, mutants.len() as u64, 0, 0], &mutants)).unwrap();
        outcomes["outcomes"][0]["scenario"]["Mutant"]["function"] = serde_json::Value::Null;
        fs::write(root.path().join("outcomes.json"), outcomes.to_string()).unwrap();
        let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
        assert_failed_with(
            "missed constant",
            &output,
            &format!("no test noticed 1 of the mutants:\n  {constant}"),
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("==> No function to probe, counted: {constant}\n")),
            "{stdout}"
        );
        let uncompiled = usize::from(include_function);
        assert!(stdout.contains(&format!(
            "==> Mutation outcomes: 0 caught, 1 missed, 0 timeout, 0 unviable, {uncompiled} not compiled, 0 uncounted"
        )), "{stdout}");
    }
}
