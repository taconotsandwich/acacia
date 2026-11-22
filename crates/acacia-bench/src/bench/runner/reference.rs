use super::{BenchmarkTarget, Run};
use acacia_bench::registry::MetricBounds;

pub(super) fn target(candidate: &BenchmarkTarget, baseline: Option<&Run>) -> BenchmarkTarget {
    let mut target = candidate.clone();
    for sample in baseline
        .into_iter()
        .flat_map(|run| &run.samples)
        .filter(|sample| {
            baseline.and_then(|run| run.sample_targets.get(&sample.id)) == Some(&candidate.id)
        })
    {
        if let Some(definition) = sample.metric.definition() {
            target
                .metrics
                .insert(sample.metric.clone(), definition.clone());
        }
    }
    target.metric = target
        .metric
        .resolve(&target.metrics)
        .expect("resolved reference metric");
    for metric in target.case_metrics.values_mut() {
        *metric = metric
            .resolve(&target.metrics)
            .expect("resolved reference case metric");
    }
    target.bounds = baseline
        .into_iter()
        .flat_map(|run| &run.samples)
        .filter(|sample| {
            baseline.and_then(|run| run.sample_targets.get(&sample.id)) == Some(&candidate.id)
        })
        .filter(|sample| sample.absolute_limit.is_some() || sample.minimum_limit.is_some())
        .map(|sample| MetricBounds {
            case: sample.id.clone(),
            metric: sample.metric.clone(),
            minimum: sample.minimum_limit,
            maximum: sample.absolute_limit,
        })
        .collect();
    target
}
