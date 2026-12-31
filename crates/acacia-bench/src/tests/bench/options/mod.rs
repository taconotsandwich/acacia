use super::*;

fn strings<const N: usize>(args: [&str; N]) -> Vec<String> {
    args.into_iter().map(str::to_string).collect()
}

#[test]
fn defaults_select_every_case_and_five_repeats() {
    let options = BenchOptions::parse("run", Vec::new()).unwrap();
    assert_eq!(options.set, "all");
    assert_eq!(options.repeat, 5);
    assert_eq!(options.baseline, None);
    assert_eq!(options.reason, None);
    assert_eq!(options.engine_profile, None);
    assert!(!options.set_baseline);
    assert!(!options.quiet);
    assert!(!options.help);
}

#[test]
fn parses_selection_and_quiet_repeats() {
    let options = BenchOptions::parse("run", strings(["core", "--quiet", "--repeat=7"])).unwrap();
    assert_eq!(options.set, "core");
    assert_eq!(options.repeat, 7);
    assert!(options.quiet);
}

#[test]
fn baseline_replacement_requires_a_recorded_reason_and_compare_action() {
    let options = BenchOptions::parse(
        "compare",
        strings([
            "core",
            "--baseline",
            "linux_x86-64.release",
            "--set-baseline",
            "--reason",
            "  approved workload change  ",
        ]),
    )
    .unwrap();
    assert_eq!(options.baseline.as_deref(), Some("linux_x86-64.release"));
    assert_eq!(options.reason.as_deref(), Some("approved workload change"));
    assert!(options.set_baseline);

    for action in ["list", "check", "build", "run"] {
        let error = BenchOptions::parse(action, strings(["--set-baseline", "--reason", "reviewed"])).unwrap_err();
        assert!(error.contains("only valid with bench compare"), "{error}");
    }
    for args in [
        strings(["--set-baseline"]),
        strings(["--set-baseline", "--reason", "  "]),
    ] {
        let error = BenchOptions::parse("compare", args).unwrap_err();
        assert!(error.contains("nonempty --reason"), "{error}");
    }
    let error = BenchOptions::parse("record", strings(["--baseline=main"])).unwrap_err();
    assert!(error.contains("nonempty --reason"), "{error}");
    let error = BenchOptions::parse("compare", strings(["--reason", "reviewed"])).unwrap_err();
    assert!(error.contains("--reason requires --set-baseline"), "{error}");
}

#[test]
fn record_and_gate_measure_as_run_does_and_name_a_baseline() {
    let measured = [
        "core",
        "--repeat=1",
        "--quiet",
        "--engine-profile=2d",
        "--baseline=main",
    ];
    let gate = BenchOptions::parse("gate", strings(measured)).unwrap();
    assert_eq!((gate.set.as_str(), gate.repeat, gate.quiet), ("core", 1, true));
    assert_eq!(gate.engine_profile.as_deref(), Some("2d"));
    assert_eq!(gate.baseline.as_deref(), Some("main"));

    let mut arguments = strings(measured);
    arguments.push("--reason=main at a commit".into());
    let record = BenchOptions::parse("record", arguments.clone()).unwrap();
    assert_eq!(record.repeat, 1);
    assert_eq!(record.reason.as_deref(), Some("main at a commit"));
    let error = BenchOptions::parse("gate", arguments).unwrap_err();
    assert!(error.contains("--reason requires"), "{error}");

    for (action, arguments) in [
        ("gate", vec!["core"]),
        ("compare", vec!["core"]),
        ("record", vec!["core", "--reason=a commit"]),
    ] {
        let arguments = arguments.into_iter().map(str::to_string).collect();
        let error = BenchOptions::parse(action, arguments).unwrap_err();
        assert_eq!(error, format!("bench {action} requires --baseline NAME"));
    }
}

#[test]
fn smoke_takes_a_selection_and_an_engine_profile_only() {
    let smoke = BenchOptions::parse("smoke", strings(["editor", "--engine-profile=acacia-editor"])).unwrap();
    assert_eq!(smoke.set, "editor");
    assert_eq!(smoke.engine_profile.as_deref(), Some("acacia-editor"));
    for (option, refusal) in [
        ("--repeat=1", "bench smoke does not use run options"),
        ("--quiet", "bench smoke does not use run options"),
        ("--baseline=main", "bench smoke does not use --baseline"),
    ] {
        assert_eq!(BenchOptions::parse("smoke", strings([option])).unwrap_err(), refusal);
    }
    let error = BenchOptions::parse("list", strings(["--engine-profile=2d"])).unwrap_err();
    assert_eq!(error, "bench list does not use --engine-profile");
}

#[test]
fn baseline_names_cannot_escape_the_machine_baseline_directory() {
    for name in [
        "",
        ".",
        "..",
        "../outside",
        "a/else",
        "a\\else",
        "a..b",
        "/tmp/a",
        "C:bad",
        " bad",
    ] {
        let error = BenchOptions::parse("compare", strings(["--baseline", name])).unwrap_err();
        assert!(error.contains("baseline names"), "{name:?}: {error}");
    }
    for name in ["linux", "1.2", "host-01", "workload_baseline"] {
        let options = BenchOptions::parse("compare", strings(["--baseline", name])).unwrap();
        assert_eq!(options.baseline.as_deref(), Some(name));
    }
}

#[test]
fn repeats_are_bounded_and_single_value_options_cannot_be_repeated() {
    for repeat in ["0", "31", "-1", "NaN", "not-a-number"] {
        let error = BenchOptions::parse("run", strings([&format!("--repeat={repeat}")])).unwrap_err();
        assert!(error.contains("integer from 1 to 30"), "{error}");
    }
    for repeat in [1, 30] {
        let options = BenchOptions::parse("run", strings([&format!("--repeat={repeat}")])).unwrap();
        assert_eq!(options.repeat, repeat);
    }
    for args in [
        strings(["--baseline=a", "--baseline=b"]),
        strings(["--repeat=2", "--repeat=3"]),
        strings(["--reason=a", "--reason=b"]),
        strings(["core", "network"]),
        strings(["--allow-unavailable=gpu", "--allow-unavailable=gpu"]),
    ] {
        assert!(BenchOptions::parse("compare", args).is_err());
    }
}

#[test]
fn removed_flags_are_rejected_and_help_needs_no_runtime_or_reason() {
    for flag in [
        "--regression-threshold=5",
        "--spread-bound=15",
        "--allow-unavailable=gpu",
    ] {
        assert!(BenchOptions::parse("compare", strings([flag])).is_err());
    }
    for flag in ["-h", "--help"] {
        let options = BenchOptions::parse("run", strings([flag])).unwrap();
        assert!(options.help);
        let options = BenchOptions::parse("compare", strings([flag, "--set-baseline"])).unwrap();
        assert!(options.help);
        assert!(BenchOptions::parse("run", strings(["--bogus", flag])).is_err());
        assert!(BenchOptions::parse("run", strings(["--baseline", flag])).is_err());
    }
}

#[test]
fn subcommands_reject_unused_options() {
    for action in ["list", "check", "build", "compare"] {
        for flag in ["--repeat=3", "--quiet", "--allow-unavailable=gpu"] {
            assert!(BenchOptions::parse(action, strings([flag])).is_err(), "{action} {flag}");
        }
    }
    for action in ["list", "check", "build"] {
        assert!(BenchOptions::parse(action, strings(["--baseline=unused"])).is_err());
    }
}

#[test]
fn engine_profile_applies_to_build_and_run_and_requires_a_value() {
    for action in ["build", "run"] {
        let options = BenchOptions::parse(action, strings(["core", "--engine-profile", "2d"])).unwrap();
        assert_eq!(options.set, "core");
        assert_eq!(options.engine_profile.as_deref(), Some("2d"));

        let trimmed = BenchOptions::parse(action, strings(["--engine-profile=  editor-core  "])).unwrap();
        assert_eq!(trimmed.engine_profile.as_deref(), Some("editor-core"));

        for empty in ["", "   "] {
            let error = BenchOptions::parse(action, strings(["--engine-profile", empty])).unwrap_err();
            assert!(error.contains("non-empty value"), "{action} {empty:?}: {error}");
        }
        assert!(BenchOptions::parse(action, strings(["--engine-profile=a", "--engine-profile=b"])).is_err());
    }
    for action in ["list", "check", "compare"] {
        let error = BenchOptions::parse(action, strings(["--engine-profile", "2d"])).unwrap_err();
        assert!(error.contains("does not use --engine-profile"), "{action}: {error}");

        let help = BenchOptions::parse(action, strings(["--help", "--engine-profile", "2d"])).unwrap();
        assert!(help.help);
    }
}
