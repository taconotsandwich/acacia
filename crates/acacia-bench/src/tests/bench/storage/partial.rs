use super::*;

fn partial_samples() -> Vec<Sample> {
    vec![
        measurement(),
        Sample {
            id: "gpu.frame".into(),
            metric: crate::test_support::metric("gpu-nanoseconds"),
            values: Vec::new(),
            inconclusive: Some("UNAVAILABLE gpu".into()),
            failed: None,
            ..measurement()
        },
        Sample {
            id: "time.frame".into(),
            metric: crate::test_support::metric("nanoseconds"),
            values: vec![100.0],
            ..measurement()
        },
    ]
}

#[test]
fn partial_baselines_keep_qualified_samples_and_reasons_for_omissions() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, partial_samples());
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("Review available fixed work"),
    )
    .unwrap();

    let baseline = read_baseline(&baseline_path(home, "core", "main")).unwrap();
    assert_eq!(baseline.run.samples.len(), 1);
    assert_eq!(baseline.run.samples[0].id, "cpu.fixed-work");
    assert_eq!(baseline.run.absent["gpu.frame:gpu-nanoseconds"], "UNAVAILABLE gpu");
    assert_eq!(
        baseline.run.absent["time.frame:nanoseconds"],
        "need at least 5 independent repeats"
    );
    assert_eq!(baseline.reason, "Review available fixed work");
}

#[test]
fn newly_available_and_new_cases_have_no_baseline_yet() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, partial_samples());
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("Review available fixed work"),
    )
    .unwrap();
    let baseline = read_baseline(&baseline_path(home, "core", "main")).unwrap();
    let samples = vec![
        measurement(),
        Sample {
            id: "gpu.frame".into(),
            metric: crate::test_support::metric("gpu-nanoseconds"),
            values: vec![100.0; 5],
            ..measurement()
        },
        Sample {
            id: "new.target.work".into(),
            ..measurement()
        },
    ];
    store_run(home, samples);
    let run: Run = read(&home.join("runs/core.json")).unwrap();
    for sample in &run.samples[1..] {
        let Verdict::Inconclusive(reason) = sample_verdict(sample, &run, &baseline, "main").unwrap() else {
            panic!("expected absent baseline");
        };
        assert!(
            reason.contains(&format!("no baseline yet for {}", sample.id)),
            "{reason}"
        );
        assert!(reason.contains("re-run without --baseline"), "{reason}");
        if sample.id == "gpu.frame" {
            assert!(reason.contains("UNAVAILABLE gpu"), "{reason}");
        }
    }
    assert!(compare_all(home, "core", "source-inputs", "main", None).unwrap());
}

#[test]
fn replacing_a_partial_baseline_preserves_its_reason_and_other_namespaces() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, partial_samples());
    compare_all(home, "core", "source-inputs", "main", Some("Initial partial inventory")).unwrap();
    let original = read_baseline(&baseline_path(home, "core", "main")).unwrap();
    let network_run: Run = read(&home.join("runs/core.json")).unwrap();
    write(&home.join("runs/network.json"), &network_run).unwrap();
    compare_all(home, "network", "source-inputs", "main", Some("Network reference")).unwrap();
    let network_path = baseline_path(home, "network", "main");
    let network_bytes = fs::read(&network_path).unwrap();

    store_run(home, vec![measurement()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("Reviewed complete fixed work"),
    )
    .unwrap();
    let replaced = read_baseline(&baseline_path(home, "core", "main")).unwrap();
    assert_eq!(replaced.reason, "Reviewed complete fixed work");
    assert_eq!(
        replaced.history,
        vec![(original.recorded_at, "Initial partial inventory".into())]
    );
    assert!(replaced.run.absent.is_empty());
    assert_eq!(fs::read(network_path).unwrap(), network_bytes);
}

#[test]
fn partial_baselines_omit_the_whole_limit_breaching_target_and_keep_the_rest() {
    for minimum in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let home = &crate::test_support::namespace(directory.path());
        let mut samples = partial_samples();
        samples[2].values = vec![30.0];
        if minimum {
            samples[2].minimum_limit = Some(50.0);
        } else {
            samples[2].absolute_limit = Some(5.0);
        }
        samples[2].inconclusive = Some("busy host".into());
        samples.push(Sample {
            id: "time.other".into(),
            ..measurement()
        });
        store_run(home, samples);
        let path = home.join("runs/core.json");
        let mut run: Run = read(&path).unwrap();
        run.sample_targets.insert("time.frame".into(), "timed".into());
        run.sample_targets.insert("time.other".into(), "timed".into());
        write(&path, &run).unwrap();
        assert!(
            compare_all(
                home,
                "core",
                "source-inputs",
                "main",
                Some("Keep unaffected work despite a bound breach")
            )
            .unwrap_err()
            .contains("absolute limit breached")
        );
        let baseline = read_baseline(&baseline_path(home, "core", "main")).unwrap();
        assert_eq!(baseline.run.samples.len(), 1);
        assert_eq!(baseline.run.samples[0].id, measurement().id);
        for key in ["time.frame:nanoseconds", "time.other:instructions"] {
            assert!(baseline.run.absent[key].contains("limit breached"));
        }
    }
}

#[test]
fn a_tool_change_only_disqualifies_its_target_and_other_regressions_still_fail() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let media = Sample {
        id: "media.decode".into(),
        metric: crate::test_support::metric("bytes"),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_run(home, vec![measurement(), media.clone()]);
    let path = home.join("runs/core.json");
    let mut run: Run = read(&path).unwrap();
    run.sample_targets.insert(media.id.clone(), "media".into());
    let executable = run.artifact.directory.join("program");
    fs::write(&executable, "retained workload fixture").unwrap();
    run.artifact.programs = ["core", "media"]
        .into_iter()
        .map(|target| Program {
            target: target.into(),
            executable: executable.clone(),
            arguments: Vec::new(),
            environment: BTreeMap::new(),
            working_directory: run.artifact.directory.clone(),
        })
        .collect();
    run.artifact
        .fingerprint
        .insert("tool.media.ffmpeg".into(), "ffmpeg 7".into());
    write(&path, &run).unwrap();
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("Reviewed independent CPU and media workloads"),
    )
    .unwrap();
    let baseline = read_baseline(&baseline_path(home, "core", "main")).unwrap();

    run.artifact
        .fingerprint
        .insert("tool.media.ffmpeg".into(), "ffmpeg 8".into());
    run.samples
        .iter_mut()
        .find(|sample| sample.id == media.id)
        .unwrap()
        .values = vec![10_000.0; 5];
    assert!(
        environment_difference(&run.artifact, &baseline.run.artifact, "media", true)
            .unwrap()
            .contains("tool.media.ffmpeg")
    );
    assert_eq!(
        environment_difference(&run.artifact, &baseline.run.artifact, "core", true),
        None
    );
    assert_eq!(
        sample_verdict(&run.samples[0], &run, &baseline, "main").unwrap(),
        Verdict::Pass
    );
    write(&path, &run).unwrap();
    assert!(compare_all(home, "core", "source-inputs", "main", None).unwrap());

    run.samples[0].values = vec![1_060.0; 5];
    write(&path, &run).unwrap();
    assert!(
        compare_all(home, "core", "source-inputs", "main", None)
            .unwrap_err()
            .contains("regression")
    );
}

#[test]
fn dotted_target_names_do_not_share_tool_provenance() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    store_run(home, vec![measurement()]);
    let run: Run = read(&home.join("runs/core.json")).unwrap();
    let mut before = run.artifact.clone();
    let mut after = before.clone();
    let field = format!("{}ffmpeg", target_prefix("tool", "media.output"));
    before.fingerprint.insert(field.clone(), "old version".into());
    after.fingerprint.insert(field, "new version".into());
    assert_eq!(environment_difference(&after, &before, "media", true), None);
    assert!(
        environment_difference(&after, &before, "media.output", true)
            .unwrap()
            .contains("ffmpeg")
    );
}

#[test]
fn engine_profile_change_disqualifies_comparison_only_for_scoped_target() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let scoped = Sample {
        id: "play.pacing".into(),
        metric: crate::test_support::metric("instructions"),
        values: vec![1_000.0; 5],
        ..measurement()
    };
    store_run(home, vec![measurement(), scoped.clone()]);
    let path = home.join("runs/core.json");
    let mut run: Run = read(&path).unwrap();
    run.sample_targets.insert(scoped.id.clone(), "play-pacing".into());
    let executable = run.artifact.directory.join("program");
    fs::write(&executable, "retained program").unwrap();
    run.artifact.programs = ["core", "play-pacing"]
        .into_iter()
        .map(|target| Program {
            target: target.into(),
            executable: executable.clone(),
            arguments: Vec::new(),
            environment: BTreeMap::new(),
            working_directory: run.artifact.directory.clone(),
        })
        .collect();
    run.artifact
        .fingerprint
        .insert("tool.play-pacing.engine-packages".into(), "acacia-core".into());
    write(&path, &run).unwrap();
    compare_all(home, "core", "source-inputs", "reviewed", Some("Baseline at core")).unwrap();

    run.artifact.fingerprint.insert(
        "tool.play-pacing.engine-packages".into(),
        "acacia-audio,acacia-core".into(),
    );
    write(&path, &run).unwrap();
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
    let baseline = read_baseline(&baseline_path(home, "core", "reviewed")).unwrap();
    assert!(
        environment_difference(&run.artifact, &baseline.run.artifact, "play-pacing", true)
            .unwrap()
            .contains("tool.play-pacing.engine-packages")
    );
    assert_eq!(
        environment_difference(&run.artifact, &baseline.run.artifact, "core", true),
        None
    );

    run.artifact.fingerprint.remove("tool.play-pacing.engine-packages");
    write(&path, &run).unwrap();
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
}

#[test]
fn failed_preparation_parent_preserves_dynamic_cases_for_comparison() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let extra = Sample {
        id: "cpu.fixed-work.auxiliary".into(),
        ..measurement()
    };
    store_run(home, vec![measurement(), extra]);
    compare_all(home, "core", "source-inputs", "main", Some("Capture dynamic outputs")).unwrap();
    store_run(
        home,
        vec![Sample {
            failed: Some("target preparation failed".into()),
            values: vec![],
            ..measurement()
        }],
    );
    let error = compare_all(home, "core", "source-inputs", "main", None).unwrap_err();
    assert_eq!(error, "benchmark workload failed");
}

#[test]
fn a_failed_target_is_absent_from_an_otherwise_published_baseline() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let failed = Sample {
        id: "broken.case".into(),
        values: Vec::new(),
        failed: Some("program failed: deliberate failure".into()),
        absolute_limit: Some(0.0),
        ..measurement()
    };
    store_run(home, vec![measurement(), failed]);
    let path = home.join("runs/core.json");
    let mut run: Run = read(&path).unwrap();
    run.sample_targets.insert("broken.case".into(), "broken-target".into());
    write(&path, &run).unwrap();
    let error = compare_all(home, "core", "source-inputs", "partial", Some("keep completed targets")).unwrap_err();
    assert!(error.contains("workload failed"), "{error}");
    let baseline = read_baseline(&baseline_path(home, "core", "partial")).unwrap();
    assert_eq!(baseline.run.samples.len(), 1);
    assert_eq!(baseline.run.samples[0].id, measurement().id);
    assert_eq!(
        baseline.run.absent["broken.case:instructions"],
        "program failed: deliberate failure"
    );
    assert_eq!(baseline.reason, "keep completed targets");
    let mut current: Run = read(&home.join("runs/core.json")).unwrap();
    let original = current.samples[1].clone();
    assert_eq!(
        sample_verdict(&original, &current, &baseline, "partial").unwrap(),
        Verdict::Failed("program failed: deliberate failure".into())
    );
    current.samples[1].failed = None;
    current.samples[1].values = vec![0.0; 5];
    assert!(
        matches!(sample_verdict(&current.samples[1], &current, &baseline, "partial").unwrap(),
        Verdict::Inconclusive(reason) if reason.contains("no baseline yet"))
    );
}
