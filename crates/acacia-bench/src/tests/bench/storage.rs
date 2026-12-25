use super::super::metrics::Metric;
use super::*;

#[path = "storage/gate.rs"]
mod gate;

fn compare_all(
    home: &Path,
    selection: &str,
    provenance: &str,
    name: &str,
    reason: Option<&str>,
) -> Result<bool, String> {
    judge_run(home, selection, provenance, name, reason, ComparisonGate::All).map(|judged| judged.inconclusive > 0)
}

fn measurement() -> Sample {
    Sample {
        id: "cpu.fixed-work".into(),
        metric: crate::test_support::metric("instructions"),
        values: vec![1_000.0; 5],
        absolute_limit: None,
        minimum_limit: None,
        inconclusive: None,
        failed: None,
    }
}

fn store_run(home: &Path, samples: Vec<Sample>) {
    let directory = home.join("artifacts/prepared-core");
    fs::create_dir_all(&directory).unwrap();
    write(&directory.join("objects.json"), &BTreeMap::<String, String>::new()).unwrap();
    let sample_targets = samples
        .iter()
        .map(|sample| (sample.id.clone(), "core".into()))
        .collect();
    write(
        &home.join("runs/core.json"),
        &Run {
            id: identity(),
            artifact: Artifact {
                id: "prepared-core".into(),
                directory,
                provenance: "source-inputs".into(),
                fingerprint: BTreeMap::from([("toolchain".into(), "fixed".into())]),
                programs: Vec::new(),
            },
            samples,
            reference: None,
            baseline_name: None,
            sample_targets,
            absent: BTreeMap::new(),
        },
    )
    .unwrap();
}

#[test]
fn a_reasoned_baseline_persists_its_measurements_and_records_why_it_was_set() {
    let directory = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(directory.path());
    store_run(&home, vec![measurement()]);
    compare_all(
        &home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Accepted the fixed-work implementation"),
    )
    .unwrap();

    let path = baseline_path(&home, "core", "reviewed");
    let baseline: Baseline = read(&path).unwrap();
    assert_eq!(baseline.reason, "Accepted the fixed-work implementation");
    assert!(!baseline.recorded_at.is_empty());
    assert_eq!(baseline.run.artifact.id, "prepared-core");
    assert_eq!(baseline.run.samples[0].values, vec![1_000.0; 5]);
    compare_all(&home, "core", "source-inputs", "reviewed", None).unwrap();

    let mut regressed = measurement();
    regressed.values = vec![1_060.0; 5];
    store_run(&home, vec![regressed]);
    assert!(compare_all(&home, "core", "source-inputs", "reviewed", None).is_err());
    let retained: Baseline = read(&path).unwrap();
    assert_eq!(retained.reason, baseline.reason);
    assert_eq!(retained.run.samples[0].values, baseline.run.samples[0].values);
}

#[test]
fn empty_or_invalid_runs_cannot_create_a_baseline() {
    let directory = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(directory.path());
    let mut empty = measurement();
    empty.values.clear();
    let invalid = Sample {
        values: vec![-1.0],
        ..measurement()
    };
    for samples in [Vec::new(), vec![empty], vec![invalid]] {
        store_run(&home, samples);
        assert!(compare_all(&home, "core", "source-inputs", "unusable", Some("Initial reference")).is_err());
        assert!(!baseline_path(&home, "core", "unusable").exists());
    }
}

#[test]
fn invalid_replacements_leave_an_existing_baseline_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(directory.path());
    store_run(&home, vec![measurement()]);
    compare_all(
        &home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Original reviewed reason"),
    )
    .unwrap();
    let path = baseline_path(&home, "core", "reviewed");
    let original = fs::read(&path).unwrap();

    assert!(compare_all(&home, "core", "source-inputs", "reviewed", Some("  \n ")).is_err());
    store_run(&home, Vec::new());
    assert!(
        compare_all(
            &home,
            "core",
            "source-inputs",
            "reviewed",
            Some("Cannot replace with no data")
        )
        .is_err()
    );
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn an_absolute_limit_violation_cannot_become_the_reference() {
    let directory = tempfile::tempdir().unwrap();
    let mut sample = measurement();
    sample.absolute_limit = Some(999.0);
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![sample]);
    assert!(compare_all(home, "core", "source-inputs", "invalid", Some("Initial reference")).is_err());
    let baseline = read_baseline(&baseline_path(home, "core", "invalid")).unwrap();
    assert!(baseline.run.samples.is_empty());
    assert!(baseline.run.absent["cpu.fixed-work:instructions"].contains("limit breached"));
}

#[test]
fn storage_requires_an_absolute_path_outside_target_before_creating_directories() {
    let directory = tempfile::tempdir().unwrap();
    assert!(validate_home(Path::new("local/state")).is_err());
    let forbidden = directory.path().join("project/target/bench");
    assert!(validate_home(&forbidden).unwrap_err().contains("outside target"));
    assert!(!forbidden.exists());
    let allowed = directory.path().join("state/not-created");
    let resolved = validate_home(&allowed).unwrap();
    assert!(resolved.is_absolute());
    assert!(!resolved.exists());
}

#[cfg(unix)]
#[test]
fn symlinked_ancestors_cannot_hide_a_target_directory() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("project/target");
    fs::create_dir_all(&target).unwrap();
    let alias = directory.path().join("state-alias");
    symlink(&target, &alias).unwrap();

    let forbidden = alias.join("not-created/nested");
    assert!(validate_home(&forbidden).unwrap_err().contains("outside target"));
    assert!(!target.join("not-created").exists());
}

#[cfg(unix)]
#[test]
fn a_safe_symlinked_ancestor_resolves_without_creating_the_missing_suffix() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let state = directory.path().join("machine-state");
    fs::create_dir(&state).unwrap();
    let alias = directory.path().join("state-alias");
    symlink(&state, &alias).unwrap();

    let resolved = validate_home(&alias.join("new/nested")).unwrap();
    assert_eq!(resolved, fs::canonicalize(&state).unwrap().join("new/nested"));
    assert!(!resolved.exists());
}

#[cfg(unix)]
#[test]
fn a_dangling_symlink_cannot_defer_the_target_path_check() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let alias = directory.path().join("state-alias");
    symlink(directory.path().join("project/target"), &alias).unwrap();
    assert!(
        validate_home(&alias.join("new"))
            .unwrap_err()
            .contains("dangling symlink")
    );
}

fn store_paired_run(home: &Path, samples: Vec<Sample>, reference: Vec<Sample>, name: &str) {
    store_run(home, samples);
    let path = home.join("runs/core.json");
    let mut run: Run = read(&path).unwrap();
    for sample in &reference {
        run.sample_targets.insert(sample.id.clone(), "core".into());
    }
    run.reference = Some(reference);
    run.baseline_name = Some(name.to_owned());
    write(&path, &run).unwrap();
}

#[test]
fn timing_uses_the_freshly_paired_reference_instead_of_historical_values() {
    for metric in [
        crate::test_support::metric("nanoseconds"),
        crate::test_support::metric("gpu-nanoseconds"),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let home = &crate::test_support::namespace(directory.path());
        let original = Sample {
            metric: metric.clone(),
            values: vec![100.0; 5],
            ..measurement()
        };
        store_run(home, vec![original]);
        assert!(
            !compare_all(
                home,
                "core",
                "source-inputs",
                "reviewed",
                Some("Reserved-host reference")
            )
            .unwrap()
        );

        let reference = Sample {
            metric: metric.clone(),
            values: vec![200.0; 5],
            ..measurement()
        };
        let current = Sample {
            metric: metric.clone(),
            values: vec![210.0; 5],
            ..measurement()
        };
        store_paired_run(home, vec![current], vec![reference.clone()], "reviewed");
        assert!(!compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());

        let regressed = Sample {
            metric: metric.clone(),
            values: vec![225.0; 5],
            ..measurement()
        };
        store_paired_run(home, vec![regressed], vec![reference], "reviewed");
        assert!(compare_all(home, "core", "source-inputs", "reviewed", None).is_err());
    }
}

#[test]
fn timing_without_a_reference_for_the_requested_baseline_is_inconclusive() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let sample = Sample {
        metric: crate::test_support::metric("nanoseconds"),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_run(home, vec![sample.clone()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reserved-host reference"),
    )
    .unwrap();
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());

    store_paired_run(home, vec![sample.clone()], vec![sample.clone()], "another-baseline");
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
    store_paired_run(home, vec![sample.clone()], Vec::new(), "reviewed");
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());

    let mismatched = Sample {
        id: "another.case".to_owned(),
        ..sample.clone()
    };
    store_paired_run(home, vec![sample.clone()], vec![mismatched], "reviewed");
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
}

#[test]
fn instruction_and_counter_comparisons_keep_the_stored_reference() {
    for metric in [
        crate::test_support::metric("instructions"),
        crate::test_support::metric("bytes"),
        crate::test_support::metric("count"),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let home = &crate::test_support::namespace(directory.path());
        let sample = Sample {
            metric: metric.clone(),
            values: vec![100.0; 5],
            ..measurement()
        };
        store_run(home, vec![sample.clone()]);
        compare_all(home, "core", "source-inputs", "reviewed", Some("Reviewed fixed work")).unwrap();
        let irrelevant = Sample {
            values: vec![100_000.0; 5],
            ..sample.clone()
        };
        store_paired_run(home, vec![sample.clone()], vec![irrelevant.clone()], "another-baseline");
        assert!(!compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
        let regressed = Sample {
            values: vec![106.0; 5],
            ..sample
        };
        store_paired_run(home, vec![regressed], vec![irrelevant], "reviewed");
        assert!(compare_all(home, "core", "source-inputs", "reviewed", None).is_err());
    }
}

#[test]
fn paired_comparisons_require_the_same_environment_fingerprint() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let sample = Sample {
        metric: crate::test_support::metric("nanoseconds"),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_run(home, vec![sample.clone()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reserved-host reference"),
    )
    .unwrap();
    let stored = read_baseline(&baseline_path(home, "core", "reviewed")).unwrap().run;
    assert_eq!(stored.artifact.fingerprint["toolchain"], "fixed");
    store_paired_run(home, vec![sample.clone()], vec![sample], "reviewed");
    let path = home.join("runs/core.json");
    let mut current: Run = read(&path).unwrap();
    current
        .artifact
        .fingerprint
        .insert("toolchain".into(), "different".into());
    write(&path, &current).unwrap();
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
}

#[test]
fn stored_baselines_require_a_nonempty_reason_when_loaded_or_compared() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![measurement()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Original reviewed reason"),
    )
    .unwrap();
    let path = baseline_path(home, "core", "reviewed");
    let mut stored: Baseline = read(&path).unwrap();
    stored.reason = "  \n ".to_owned();
    write(&path, &stored).unwrap();
    assert!(read_baseline(&path).unwrap_err().contains("empty reason"));
    assert!(
        compare_all(home, "core", "source-inputs", "reviewed", None)
            .unwrap_err()
            .contains("empty reason")
    );
}

#[test]
fn measurements_with_shared_case_ids_are_matched_by_unit() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let count = Sample {
        metric: crate::test_support::metric("count"),
        values: vec![5.0; 5],
        ..measurement()
    };
    let bytes = Sample {
        metric: crate::test_support::metric("bytes"),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_run(home, vec![count.clone(), bytes.clone()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reviewed allocation counters"),
    )
    .unwrap();
    store_run(home, vec![bytes, count]);
    assert!(!compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
}

#[test]
fn a_missing_counter_cannot_silently_pass_comparison() {
    let directory = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(directory.path());
    let extra = Sample {
        id: "cpu.fixed-work.storage".into(),
        metric: crate::test_support::metric("bytes"),
        values: vec![512.0; 5],
        ..measurement()
    };
    store_run(&home, vec![measurement(), extra]);
    compare_all(&home, "core", "source-inputs", "complete", Some("Review all counters")).unwrap();
    store_run(&home, vec![measurement()]);
    assert!(
        compare_all(&home, "core", "source-inputs", "complete", None)
            .unwrap_err()
            .contains("disappeared")
    );
}

#[test]
fn missing_runtime_identity_only_disqualifies_its_own_target() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let bytes = Sample {
        id: "bytes.independent".into(),
        metric: crate::test_support::metric("bytes"),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_run(home, vec![measurement(), bytes]);
    let path = home.join("runs/core.json");
    let mut run: Run = read(&path).unwrap();
    run.artifact
        .fingerprint
        .insert("runtime.core.gpu-adapter".into(), "adapter-a".into());
    run.sample_targets
        .insert("bytes.independent".into(), "independent".into());
    write(&path, &run).unwrap();
    compare_all(
        home,
        "core",
        "source-inputs",
        "device",
        Some("Reviewed adapter and independent bytes"),
    )
    .unwrap();

    run.artifact.fingerprint.remove("runtime.core.gpu-adapter");
    write(&path, &run).unwrap();
    assert!(compare_all(home, "core", "source-inputs", "device", None).unwrap());

    run.samples
        .iter_mut()
        .find(|sample| sample.id == "bytes.independent")
        .unwrap()
        .values = vec![106.0; 5];
    write(&path, &run).unwrap();
    assert!(
        compare_all(home, "core", "source-inputs", "device", None)
            .unwrap_err()
            .contains("regression")
    );
}

#[test]
fn a_result_without_target_ownership_cannot_be_baselined() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![measurement()]);
    let path = home.join("runs/core.json");
    let mut run: Run = read(&path).unwrap();
    run.sample_targets.clear();
    write(&path, &run).unwrap();
    assert!(
        compare_all(
            home,
            "core",
            "source-inputs",
            "invalid",
            Some("A reason cannot replace identity")
        )
        .unwrap_err()
        .contains("target identity")
    );
}

#[test]
fn baseline_history_keeps_only_the_ten_most_recent_prior_reasons() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![measurement()]);
    compare_all(home, "core", "source-inputs", "reviewed", Some("Eleventh")).unwrap();
    let path = baseline_path(home, "core", "reviewed");
    let mut existing: Baseline = read(&path).unwrap();
    existing.history = (0..11)
        .map(|index| (format!("t{index}"), format!("Legacy {index}")))
        .collect();
    write(&path, &existing).unwrap();
    compare_all(home, "core", "source-inputs", "reviewed", Some("Twelfth")).unwrap();
    let updated: Baseline = read(&path).unwrap();
    assert_eq!(updated.history.len(), 10);
    assert_eq!(updated.history[0].1, "Legacy 2");
    assert_eq!(updated.history[9].1, "Eleventh");
    assert_eq!(updated.reason, "Twelfth");
}

#[test]
fn compare_without_baseline_still_fails_on_absolute_limit_breach_and_workload_failure() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());

    let mut breached = measurement();
    breached.absolute_limit = Some(999.0);
    store_run(home, vec![breached]);
    assert!(
        compare_all(home, "core", "source-inputs", "missing-baseline", None)
            .unwrap_err()
            .contains("absolute limit breached")
    );

    let mut failed = measurement();
    failed.failed = Some("broken".into());
    store_run(home, vec![failed]);
    assert!(
        compare_all(home, "core", "source-inputs", "missing-baseline", None)
            .unwrap_err()
            .contains("workload failed")
    );

    store_run(home, vec![measurement()]);
    assert!(compare_all(home, "core", "source-inputs", "missing-baseline", None).unwrap());
}

#[path = "storage/persistence.rs"]
mod persistence;

#[path = "storage/noise.rs"]
mod noise;

#[path = "storage/namespaces.rs"]
mod namespaces;

#[path = "storage/partial.rs"]
mod partial;

#[path = "storage/values.rs"]
mod values;

#[path = "storage/shared.rs"]
mod shared;

#[test]
fn every_process_names_its_runs_with_the_same_length() {
    let short = identity_of(1_798_146_932_109_635_435, 1);
    assert_eq!(short, "1798146932109635435-0000000001");
    assert_eq!(short.len(), identity_of(1_798_146_932_109_635_435, u32::MAX).len());
}
