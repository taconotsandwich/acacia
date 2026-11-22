use super::*;

#[test]
fn quiet_qualification_follows_metric_policy_and_never_suppresses_absolute_limits() {
    let (directory, mut timed) = setup();
    fs::write(
        directory.path().join("workload.py"),
        r#"import json
import os
import sys

case, metric = sys.argv[1:]
with open(os.environ["ACACIA_BENCH_OUTPUT"], "a") as output:
    output.write(json.dumps({"case": case, "metric": metric, "value": 1}) + "\n")
"#,
    )
    .unwrap();
    timed.build = None;
    timed.id = "policy-time".into();
    timed.cases = vec!["policy.time".into()].into();
    let nanoseconds = Metric::from("nanoseconds");
    let definition = timed.metrics.get_mut(&nanoseconds).unwrap();
    definition.quiet = false;
    definition.paired = false;
    definition.minimum_repeats = 1;
    timed.metrics.get_mut(&Metric::from("count")).unwrap().quiet = true;
    timed.metric = nanoseconds.resolve(&timed.metrics).unwrap();
    timed.command = Some(vec![
        "python3".into(),
        "{output}/workload.py".into(),
        timed.cases[0].clone(),
        timed.metric.to_string(),
    ]);
    let mut counter = timed.clone();
    counter.id = "policy-counter".into();
    counter.cases = vec!["policy.counter".into()].into();
    counter.metric = Metric::from("count").resolve(&counter.metrics).unwrap();
    counter.command.as_mut().unwrap()[2] = counter.cases[0].clone();
    counter.command.as_mut().unwrap()[3] = counter.metric.to_string();
    let selection = BenchmarkSelection {
        targets: vec![timed, counter],
        ..Default::default()
    };
    let options =
        BenchOptions::parse("run", vec!["external-set".into(), "--repeat=1".into()]).unwrap();
    assert!(!options.quiet);
    let temporary = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(temporary.path());
    assert!(run_at(directory.path(), &selection, &options, &home).unwrap());
    let path = home.join("runs/external-set.json");
    let run: Run = storage::read(&path).unwrap();
    let timed = run
        .samples
        .iter()
        .find(|sample| sample.id == "policy.time")
        .unwrap();
    assert_eq!(timed.values, [1.0]);
    assert!(timed.inconclusive.is_none());
    assert!(timed.failed.is_none());
    let counter = run
        .samples
        .iter()
        .find(|sample| sample.id == "policy.counter")
        .unwrap();
    assert_eq!(counter.values, [1.0]);
    assert!(
        counter.inconclusive.as_deref().unwrap().contains("--quiet"),
        "{:?}",
        counter.inconclusive
    );
    assert!(counter.failed.is_none());

    for index in 0..selection.targets.len() {
        let mut bounded = selection.clone();
        let target = &mut bounded.targets[index];
        let case = target.cases[0].clone();
        target.bounds.push(acacia_bench::registry::MetricBounds {
            case: case.clone(),
            metric: target.metric.clone(),
            minimum: None,
            maximum: Some(0.0),
        });
        assert!(
            run_at(directory.path(), &bounded, &options, &home)
                .unwrap_err()
                .contains("absolute limit")
        );
        let failed: Run = storage::read(&path).unwrap();
        let sample = failed
            .samples
            .iter()
            .find(|sample| sample.id == case)
            .unwrap();
        assert!(sample.failed.is_none());
        assert!(!sample.values.is_empty());
        assert!(sample.values.iter().all(|value| *value == 1.0));
        assert_eq!(
            super::super::super::super::metrics::absolute(sample).unwrap(),
            Some(super::super::super::super::metrics::Verdict::Regression)
        );
    }
}
