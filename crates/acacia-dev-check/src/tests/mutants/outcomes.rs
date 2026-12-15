use super::*;

fn counts(caught: u64, missed: u64, timeout: u64) -> MutationOutcomes {
    MutationOutcomes {
        total_mutants: caught + missed + timeout,
        caught,
        missed,
        timeout,
        ..MutationOutcomes::default()
    }
}

fn mutant(name: &str, summary: &str) -> Outcome {
    let line = name.split(':').nth(1).unwrap().parse().unwrap();
    Outcome {
        scenario: Scenario::Mutant {
            name: name.to_string(),
            package: "game".to_string(),
            file: "src/lib.rs".to_string(),
            function: Some(Function {
                span: Span {
                    start: Position { line, column: 1 },
                },
            }),
        },
        summary: summary.to_string(),
    }
}

#[test]
fn summary_names_all_outcomes_and_missed_report() {
    let outcomes = MutationOutcomes {
        total_mutants: 15,
        caught: 6,
        missed: 2,
        timeout: 2,
        unviable: 3,
        uncounted: vec![
            ("src/lib.rs:1:1: replace f with ()".to_string(), Category::Equivalent),
            ("src/lib.rs:2:1: replace g with ()".to_string(), Category::Gpu),
            ("src/lib.rs:3:1: replace h with ()".to_string(), Category::Gpu),
            ("src/lib.rs:5:1: replace a with ()".to_string(), Category::AudioDevice),
        ],
        not_compiled: vec!["src/lib.rs:4:1: replace k with ()".to_string()],
        ..MutationOutcomes::default()
    };
    // A timed-out mutant counts as caught, and is still named on its own.
    // The line names both the engine profile and whether GPU tests ran for this package.
    assert_eq!(
        summary_line(
            &outcomes,
            Path::new("target/mutants/game/mutants.out/missed.txt"),
            "2d (given, 23 packages)",
            &PackageGpu::NoHostGpu,
        )
        .unwrap(),
        "==> Mutation outcomes: 6 caught, 2 missed, 2 timeout, 3 unviable, 1 not compiled, 4 uncounted (1 \
         equivalent, 0 production, 2 gpu, 1 audio-device), score 80.00%; engine profile 2d (given, 23 packages); \
         gpu tests off (no usable GPU); target/mutants/game/mutants.out/missed.txt"
    );
    let adapter = "'AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete";
    let ran = PackageGpu::Ran {
        adapter: adapter.to_string(),
        steps: vec!["gpu.game-pass".to_string()],
    };
    assert_eq!(
        summary_line(
            &outcomes,
            Path::new("target/mutants/game/mutants.out/missed.txt"),
            "2d (given, 23 packages)",
            &ran,
        )
        .unwrap(),
        "==> Mutation outcomes: 6 caught, 2 missed, 2 timeout, 3 unviable, 1 not compiled, 4 uncounted (1 \
         equivalent, 0 production, 2 gpu, 1 audio-device), score 80.00%; engine profile 2d (given, 23 packages); \
         gpu tests on 'AMD Radeon RX 9070 XT (RADV GFX1201)' on Vulkan, driver 109060100, class Discrete; \
         target/mutants/game/mutants.out/missed.txt"
    );
    let none_for_package = PackageGpu::NoneForPackage {
        adapter: adapter.to_string(),
        has_gpu_entries: true,
    };
    assert_eq!(
        summary_line(
            &outcomes,
            Path::new("target/mutants/game/mutants.out/missed.txt"),
            "2d (given, 23 packages)",
            &none_for_package,
        )
        .unwrap(),
        "==> Mutation outcomes: 6 caught, 2 missed, 2 timeout, 3 unviable, 1 not compiled, 4 uncounted (1 \
         equivalent, 0 production, 2 gpu, 1 audio-device), score 80.00%; engine profile 2d (given, 23 packages); \
         gpu tests off (no gpu-tier step for package; gpu entries uncounted; host 'AMD Radeon RX 9070 XT (RADV \
         GFX1201)' on Vulkan, driver 109060100, class Discrete); target/mutants/game/mutants.out/missed.txt"
    );

    let output = tempfile::tempdir().unwrap();
    let missed_path = output.path().join("missed.txt");
    let summary = summary_line(&outcomes, &missed_path, "2d (given, 23 packages)", &ran).unwrap();
    write_report(&outcomes, &missed_path, "2d (given, 23 packages)", &ran, &summary).unwrap();
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(output.path().join("report.json")).unwrap()).unwrap();
    assert_eq!(report["gpu_tests"], true);
    assert_eq!(report["gpu_status"], "ran");
    assert_eq!(report["gpu_adapter"], adapter);
    assert_eq!(report["gpu_steps"], serde_json::json!(["gpu.game-pass"]));
    assert_eq!(report["uncounted"]["gpu"], 2);
    assert_eq!(report["uncounted"]["audio_device"], 1);
    assert_eq!(report["summary"], summary);

    let summary = summary_line(&outcomes, &missed_path, "2d (given, 23 packages)", &none_for_package).unwrap();
    write_report(
        &outcomes,
        &missed_path,
        "2d (given, 23 packages)",
        &none_for_package,
        &summary,
    )
    .unwrap();
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(output.path().join("report.json")).unwrap()).unwrap();
    assert_eq!(report["gpu_tests"], false);
    assert_eq!(report["gpu_status"], "no-gpu-step-uncounted");
    assert_eq!(report["gpu_adapter"], adapter);
    assert_eq!(report["gpu_steps"], serde_json::json!([]));
}

#[test]
fn the_score_counts_a_timed_out_mutant_as_caught() {
    assert_eq!(score(&counts(0, 0, 2)).unwrap(), 100.0);
    assert_eq!(score(&counts(1, 2, 1)).unwrap(), 50.0);
    assert_eq!(score(&counts(0, 1, 0)).unwrap(), 0.0);
    assert_eq!(score_parts(&counts(3, 1, 2)).unwrap(), (5, 6));
    assert!(
        score(&counts(0, 0, 0))
            .unwrap_err()
            .contains("zero mutants were tested")
    );
}

#[test]
fn a_run_of_only_ledgered_mutants_counts_none_and_is_not_inert() {
    let mut outcomes = MutationOutcomes {
        total_mutants: 2,
        unviable: 1,
        uncounted: vec![("src/lib.rs:1:1: replace f with ()".to_string(), Category::Production)],
        ..MutationOutcomes::default()
    };
    assert_eq!(score_parts(&outcomes).unwrap(), (0, 0));
    assert_eq!(score(&outcomes).unwrap(), 100.0);

    outcomes.uncounted.clear();
    outcomes.not_compiled = vec!["src/lib.rs:2:1: replace g with ()".to_string()];
    assert_eq!(score(&outcomes).unwrap(), 100.0);

    outcomes.not_compiled.clear();
    assert!(
        score(&outcomes)
            .unwrap_err()
            .contains("an empty score denominator means the gate is inert")
    );
}

#[test]
fn a_run_is_all_unviable_only_when_it_found_mutants_and_tested_none() {
    let unviable = |caught, missed, timeout, unviable| MutationOutcomes {
        unviable,
        ..counts(caught, missed, timeout)
    };
    assert!(all_unviable(&unviable(0, 0, 0, 1)));
    assert!(all_unviable(&unviable(0, 0, 0, 3)));
    assert!(!all_unviable(&unviable(0, 0, 0, 0)));
    assert!(!all_unviable(&unviable(1, 0, 0, 2)));
    assert!(!all_unviable(&unviable(0, 1, 0, 2)));
    assert!(!all_unviable(&unviable(0, 0, 1, 2)));
}

#[test]
fn survivors_are_the_missed_mutants_but_the_ledgered_and_uncompiled_ones() {
    let mut outcomes = MutationOutcomes {
        outcomes: vec![
            Outcome {
                scenario: Scenario::Baseline,
                summary: "Success".to_string(),
            },
            mutant("src/lib.rs:1:1: replace f with ()", "MissedMutant"),
            mutant("src/lib.rs:2:5: replace < with >", "CaughtMutant"),
            mutant("src/lib.rs:3:5: replace g with 0", "MissedMutant"),
            mutant("src/lib.rs:4:5: replace h with 1", "Timeout"),
        ],
        uncounted: vec![("src/lib.rs:3:5: replace g with 0".to_string(), Category::Equivalent)],
        not_compiled: vec!["src/lib.rs:5:5: replace k with 0".to_string()],
        ..counts(1, 1, 1)
    };
    outcomes
        .outcomes
        .push(mutant("src/lib.rs:5:5: replace k with 0", "MissedMutant"));
    let mut without_function = mutant("src/lib.rs:6:5: replace m with 0", "MissedMutant");
    if let Scenario::Mutant { function, .. } = &mut without_function.scenario {
        *function = None;
    }
    outcomes.outcomes.push(without_function);
    assert_eq!(
        survivors(&outcomes),
        ["src/lib.rs:1:1: replace f with ()", "src/lib.rs:6:5: replace m with 0"]
    );
    let missed = counted_misses(&outcomes);
    let probed: Vec<_> = missed
        .iter()
        .map(|mutant| (mutant.name.as_str(), mutant.file.as_str(), mutant.function))
        .collect();
    assert_eq!(
        probed,
        [
            ("src/lib.rs:1:1: replace f with ()", "src/lib.rs", Some((1, 1))),
            ("src/lib.rs:6:5: replace m with 0", "src/lib.rs", None)
        ]
    );
}

#[test]
fn a_report_names_each_mutant_and_what_it_came_to() {
    let output = tempfile::tempdir().unwrap();
    fs::create_dir(output.path().join("mutants.out")).unwrap();
    fs::write(
        output.path().join("mutants.out/outcomes.json"),
        r#"{"total_mutants":1,"missed":1,"caught":0,"timeout":0,"unviable":0,"success":0,"outcomes":[
            {"scenario":"Baseline","summary":"Success","phase_results":[]},
            {"scenario":{"Mutant":{"name":"src/lib.rs:1:1: replace f with ()","package":"game","file":"src/lib.rs",
             "function":{"function_name":"f","return_type":"","span":{"start":{"line":1,"column":1},
             "end":{"line":1,"column":10}}},"span":{"start":{"line":1,"column":1},"end":{"line":1,"column":10}},
             "replacement":"()","genre":"FnValue"}},"summary":"MissedMutant","phase_results":[]}
        ]}"#,
    )
    .unwrap();
    let (outcomes, missed_path) = read_outcomes(output.path()).unwrap();
    assert_eq!(missed_path, output.path().join("mutants.out/missed.txt"));
    assert_eq!(outcomes.missed, 1);
    assert!(matches!(outcomes.outcomes[0].scenario, Scenario::Baseline));
    assert_eq!(survivors(&outcomes), ["src/lib.rs:1:1: replace f with ()"]);
    let missed = counted_misses(&outcomes);
    assert_eq!(
        (missed[0].file.as_str(), missed[0].function),
        ("src/lib.rs", Some((1, 1)))
    );
}
