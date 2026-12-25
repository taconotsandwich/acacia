use super::*;

fn set_os(home: &Path, os: &str) {
    let path = home.join("runs/core.json");
    let mut run: Run = read(&path).unwrap();
    run.artifact.fingerprint.insert("os".into(), os.into());
    write(&path, &run).unwrap();
}

fn candidate(home: &Path, metric: Metric, os: &str, inconclusive: Option<&str>) {
    let baseline = Sample {
        metric: metric.clone(),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_run(home, vec![baseline.clone()]);
    set_os(home, os);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reviewed fixed workload"),
    )
    .unwrap();
    let current = Sample {
        values: vec![120.0; 5],
        inconclusive: inconclusive.map(str::to_owned),
        failed: None,
        ..baseline.clone()
    };
    store_paired_run(home, vec![current], vec![baseline], "reviewed");
    set_os(home, os);
}

#[test]
fn local_comparisons_fail_every_conclusive_regression() {
    for os in ["linux", "windows", "macos"] {
        for metric in [
            crate::test_support::metric("instructions"),
            crate::test_support::metric("bytes"),
            crate::test_support::metric("count"),
            crate::test_support::metric("nanoseconds"),
            crate::test_support::metric("gpu-nanoseconds"),
        ] {
            let storage_directory = tempfile::tempdir().unwrap();
            let home_path = crate::test_support::namespace(storage_directory.path());
            let home = home_path.as_path();
            candidate(home, metric.clone(), os, None);
            assert_eq!(
                judge_run(home, "core", "source-inputs", "reviewed", None, ComparisonGate::All),
                Err("benchmark regression".into()),
                "{os} {metric:?}"
            );
        }
    }
}

#[test]
fn ci_comparisons_gate_only_linux_instruction_regressions() {
    for os in ["linux", "windows", "macos"] {
        for metric in [
            crate::test_support::metric("instructions"),
            crate::test_support::metric("bytes"),
            crate::test_support::metric("count"),
            crate::test_support::metric("nanoseconds"),
            crate::test_support::metric("gpu-nanoseconds"),
        ] {
            let storage_directory = tempfile::tempdir().unwrap();
            let home_path = crate::test_support::namespace(storage_directory.path());
            let home = home_path.as_path();
            candidate(home, metric.clone(), os, None);
            let result = judge_run(
                home,
                "core",
                "source-inputs",
                "reviewed",
                None,
                ComparisonGate::LinuxInstructions,
            );
            if os == "linux" && metric == crate::test_support::metric("instructions") {
                assert_eq!(result, Err("benchmark regression".into()));
            } else {
                let judged = Judged {
                    conclusive: 1,
                    inconclusive: 0,
                };
                assert_eq!(result, Ok(judged), "{os} {metric:?} must be advisory");
            }
        }
    }
}

#[test]
fn ci_advisories_do_not_reclassify_noisy_measurements() {
    for metric in [
        crate::test_support::metric("instructions"),
        crate::test_support::metric("bytes"),
        crate::test_support::metric("nanoseconds"),
    ] {
        let storage_directory = tempfile::tempdir().unwrap();
        let home_path = crate::test_support::namespace(storage_directory.path());
        let home = home_path.as_path();
        candidate(home, metric.clone(), "linux", Some("busy qualification host"));
        assert_eq!(
            judge_run(
                home,
                "core",
                "source-inputs",
                "reviewed",
                None,
                ComparisonGate::LinuxInstructions
            ),
            Ok(Judged {
                conclusive: 0,
                inconclusive: 1,
            })
        );
    }
    for metric in [
        crate::test_support::metric("instructions"),
        crate::test_support::metric("nanoseconds"),
    ] {
        let storage_directory = tempfile::tempdir().unwrap();
        let home_path = crate::test_support::namespace(storage_directory.path());
        let home = home_path.as_path();
        candidate(home, metric.clone(), "linux", None);
        let path = home.join("runs/core.json");
        let mut run: Run = read(&path).unwrap();
        run.samples[0].values = vec![100.0, 200.0, 800.0, 1.0, 350.0];
        write(&path, &run).unwrap();
        assert_eq!(
            judge_run(
                home,
                "core",
                "source-inputs",
                "reviewed",
                None,
                ComparisonGate::LinuxInstructions
            ),
            Ok(Judged {
                conclusive: 0,
                inconclusive: 1,
            })
        );
    }
}

#[test]
fn comparison_gate_parsing_is_explicit_and_rejects_unknown_values() {
    assert_eq!(ComparisonGate::parse(None), Ok(ComparisonGate::All));
    assert_eq!(ComparisonGate::parse(Some("all")), Ok(ComparisonGate::All));
    assert_eq!(
        ComparisonGate::parse(Some("linux-instructions")),
        Ok(ComparisonGate::LinuxInstructions)
    );
    for value in ["", "ci", "linux", "instructions", "ALL", " linux-instructions"] {
        assert!(
            ComparisonGate::parse(Some(value))
                .unwrap_err()
                .contains("unknown ACACIA_BENCH_GATE")
        );
    }
}

#[cfg(unix)]
#[test]
fn shared_ci_worker_entrypoint_exports_the_instruction_gate_to_its_workload() {
    let input = tempfile::tempdir().unwrap();
    let runtime = input.path().join("recipes/runtime");
    fs::create_dir_all(&runtime).unwrap();
    fs::write(runtime.join("_worker"), "printf '%s' \"$ACACIA_BENCH_GATE\"\n").unwrap();
    let entrypoint = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/ci/worker-runtime");
    let output = std::process::Command::new("bash")
        .arg(entrypoint)
        .arg("_worker")
        .env("ACACIA_INPUT", input.path())
        .env("ACACIA_BENCH_GATE", "all")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.stdout, b"linux-instructions");
}

#[test]
fn a_gate_passes_only_when_it_judged_something() {
    let judged = |conclusive, inconclusive| Judged {
        conclusive,
        inconclusive,
    };
    assert_eq!(judged(1, 0).gate(), Ok(()));
    assert_eq!(judged(1, 7).gate(), Ok(()));
    for empty in [judged(0, 7), judged(0, 0)] {
        let error = empty.gate().unwrap_err();
        assert!(error.contains("no sample could be judged"), "{error}");
    }
}
