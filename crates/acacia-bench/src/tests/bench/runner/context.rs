use super::*;

fn batch(context: Option<&str>) -> Batch {
    Batch {
        samples: vec![
            sample(
                "core.case",
                crate::test_support::metric("instructions"),
                100.0,
            ),
            sample("core.case", crate::test_support::metric("bytes"), 64.0),
        ],
        context: context
            .map(|value| BTreeMap::from([("gpu-adapter".into(), value.into())]))
            .unwrap_or_default(),
    }
}

fn baseline(context: &str) -> Artifact {
    Artifact {
        id: "baseline".into(),
        directory: Path::new("baseline").into(),
        provenance: "source".into(),
        fingerprint: BTreeMap::from([("runtime.target.gpu-adapter".into(), context.into())]),
        programs: vec![program("target")],
    }
}

#[test]
fn each_declared_secondary_measurement_must_be_present_for_active_cases() {
    let mut target = target();
    target
        .bounds
        .push(super::super::super::registry::MetricBounds {
            case: "core.case.storage".into(),
            metric: crate::test_support::metric("bytes"),
            minimum: None,
            maximum: None,
        });
    let mut measured = batch(None);
    measured.samples.pop();
    assert!(
        validate(&target, &["core.case"], &measured)
            .unwrap_err()
            .contains("bounded measurement")
    );
    measured.samples.push(sample(
        "core.case.storage",
        crate::test_support::metric("bytes"),
        64.0,
    ));
    assert!(validate(&target, &["core.case"], &measured).is_ok());

    target.cases.push("inactive.case".into());
    target
        .bounds
        .push(super::super::super::registry::MetricBounds {
            case: "inactive.case".into(),
            metric: crate::test_support::metric("count"),
            minimum: None,
            maximum: Some(0.0),
        });
    assert!(validate(&target, &["core.case"], &measured).is_ok());
}

#[test]
fn a_pair_must_use_the_stored_device_and_the_same_actual_device() {
    let target = target();
    let baseline = baseline("adapter-a");
    let mut current = batch(Some("adapter-a"));
    let mut reference = batch(Some("adapter-a"));
    assert!(
        qualify_context(&target, Some(&baseline), &mut current, Some(&mut reference)).is_none()
    );
    assert!(
        current
            .samples
            .iter()
            .all(|sample| sample.inconclusive.is_none())
    );

    reference
        .context
        .insert("gpu-adapter".into(), "adapter-b".into());
    let reason =
        qualify_context(&target, Some(&baseline), &mut current, Some(&mut reference)).unwrap();
    assert!(reason.contains("runtime.target.gpu-adapter"), "{reason}");
    assert!(
        reason.contains("adapter-a") && reason.contains("adapter-b"),
        "{reason}"
    );
    assert!(
        current
            .samples
            .iter()
            .chain(&reference.samples)
            .all(|sample| {
                sample.failed.is_none() && sample.inconclusive.as_deref() == Some(reason.as_str())
            })
    );
    current
        .context
        .insert("gpu-adapter".into(), "adapter-b".into());
    let reason =
        qualify_context(&target, Some(&baseline), &mut current, Some(&mut reference)).unwrap();
    assert!(reason.contains("runtime.target.gpu-adapter"), "{reason}");
    assert!(reason.contains("baseline=Some(\"adapter-a\")"), "{reason}");
    assert!(reason.contains("current=Some(\"adapter-b\")"), "{reason}");
}

#[test]
fn missing_device_context_disqualifies_both_sides_and_secondary_metrics() {
    let target = target();
    let baseline = baseline("adapter-a");
    for missing_candidate in [false, true] {
        let mut current = batch(if missing_candidate {
            None
        } else {
            Some("adapter-a")
        });
        let mut reference = batch(if missing_candidate {
            Some("adapter-a")
        } else {
            None
        });
        let reason =
            qualify_context(&target, Some(&baseline), &mut current, Some(&mut reference)).unwrap();
        assert!(reason.contains("runtime.target.gpu-adapter"), "{reason}");
        for result in [&current, &reference] {
            assert!(result.samples.iter().all(|sample| {
                sample
                    .inconclusive
                    .as_deref()
                    .is_some_and(|reason| reason.contains("runtime.target.gpu-adapter"))
            }));
        }
    }
}

#[test]
fn missing_context_keeps_an_existing_noise_reason() {
    let mut current = batch(None);
    current.samples[0].inconclusive = Some("host busy".into());
    qualify_context(&target(), Some(&baseline("adapter-a")), &mut current, None).unwrap();
    let reason = current.samples[0].inconclusive.as_deref().unwrap();
    assert!(reason.contains("host busy"), "{reason}");
    assert!(reason.contains("runtime.target.gpu-adapter"), "{reason}");
    assert!(current.samples[1].inconclusive.is_some());
}

#[test]
fn real_time_requires_quietness_and_counters_do_not() {
    let mut target = target();
    target.metric = crate::test_support::metric("nanoseconds");
    target.quiet = true;
    assert!(needs_quiet(&target, &["core.case"]));
    target.timing_source = acacia_bench::registry::TimingSource::Workload;
    target.quiet = false;
    assert!(!needs_quiet(&target, &["core.case"]));
    target.timing_source = acacia_bench::registry::TimingSource::Host;
    target.runner = Runner::CargoExample;
    target.metric = crate::test_support::metric("bytes");
    target.quiet = false;
    assert!(!needs_quiet(&target, &["core.case"]));
}

#[test]
fn unavailable_batches_include_required_child_units_and_limits() {
    let mut target = target();
    target.bounds = vec![
        super::super::super::registry::MetricBounds {
            case: "core.case".into(),
            metric: crate::test_support::metric("bytes"),
            minimum: None,
            maximum: Some(64.0),
        },
        super::super::super::registry::MetricBounds {
            case: "core.case.deadline-misses".into(),
            metric: crate::test_support::metric("count"),
            minimum: Some(0.0),
            maximum: Some(0.0),
        },
        super::super::super::registry::MetricBounds {
            case: "inactive.case".into(),
            metric: crate::test_support::metric("count"),
            minimum: None,
            maximum: Some(0.0),
        },
    ];
    let batch = unqualified(&target, &["core.case"], "UNAVAILABLE gpu");
    validate(&target, &["core.case"], &batch).unwrap();
    assert_eq!(batch.samples.len(), 3);
    assert!(batch.samples.iter().all(|sample| {
        sample.values.is_empty() && sample.inconclusive.as_deref() == Some("UNAVAILABLE gpu")
    }));
    let child = batch
        .samples
        .iter()
        .find(|sample| sample.id == "core.case.deadline-misses")
        .unwrap();
    assert_eq!(child.metric, crate::test_support::metric("count"));
    assert_eq!(child.minimum_limit, Some(0.0));
    assert_eq!(child.absolute_limit, Some(0.0));
    let bytes = batch
        .samples
        .iter()
        .find(|sample| sample.metric == crate::test_support::metric("bytes"))
        .unwrap();
    assert_eq!(bytes.absolute_limit, Some(64.0));
}

#[path = "context_execution.rs"]
mod execution;
