use super::*;

pub(super) fn mark_failed(
    target: &BenchmarkTarget,
    cases: &[&str],
    reason: &str,
    samples: &mut Vec<Sample>,
) {
    for sample in &mut *samples {
        if within_cases(&sample.id, cases) {
            sample.failed.get_or_insert_with(|| reason.into());
        }
    }
    let mut failures = unqualified(target, cases, "").samples;
    for sample in &mut failures {
        sample.inconclusive = None;
        sample.failed = Some(reason.into());
    }
    merge(samples, failures);
}

pub(super) fn mark_unqualified(
    target: &BenchmarkTarget,
    cases: &[&str],
    reason: &str,
    samples: &mut Vec<Sample>,
    reference: Option<&mut Vec<Sample>>,
) {
    for destination in std::iter::once(samples).chain(reference) {
        for sample in &mut *destination {
            if cases
                .iter()
                .any(|case| sample.id == *case || sample.id.starts_with(&format!("{case}.")))
            {
                sample.inconclusive = Some(reason.into());
            }
        }
        merge(destination, unqualified(target, cases, reason).samples);
    }
}

pub(super) fn metric(target: &BenchmarkTarget, case: &str) -> Metric {
    target
        .case_metrics
        .get(case)
        .cloned()
        .unwrap_or_else(|| target.metric.clone())
}

pub(super) fn unqualified(target: &BenchmarkTarget, cases: &[&str], reason: &str) -> Batch {
    let mut samples: Vec<_> = cases
        .iter()
        .map(|case| Sample {
            id: (*case).into(),
            metric: metric(target, case),
            values: Vec::new(),
            absolute_limit: None,
            minimum_limit: None,
            inconclusive: Some(reason.into()),
            failed: None,
        })
        .collect();
    for bound in target
        .bounds
        .iter()
        .map(|bound| {
            (
                bound.case.as_str(),
                bound.metric.clone(),
                bound.maximum,
                bound.minimum,
            )
        })
        .chain(
            target
                .required_outputs
                .iter()
                .map(|output| (output.case.as_str(), output.metric.clone(), None, None)),
        )
    {
        let (case, metric, maximum, minimum) = bound;
        if within_cases(case, cases)
            && !samples
                .iter()
                .any(|sample| sample.id == case && sample.metric == metric)
        {
            samples.push(Sample {
                id: case.into(),
                metric,
                values: Vec::new(),
                absolute_limit: maximum,
                minimum_limit: minimum,
                inconclusive: Some(reason.into()),
                failed: None,
            });
        }
    }
    apply_limits(target, &mut samples);
    Batch {
        samples,
        context: BTreeMap::new(),
    }
}

pub(super) fn within_cases(id: &str, cases: &[&str]) -> bool {
    cases
        .iter()
        .any(|case| id == *case || id.starts_with(&format!("{case}.")))
}

pub(super) fn validate(
    target: &BenchmarkTarget,
    cases: &[&str],
    batch: &Batch,
) -> Result<(), String> {
    for case in cases {
        if !batch.samples.iter().any(|sample| {
            (sample.id == *case || sample.id.starts_with(&format!("{case}.")))
                && sample.metric == metric(target, case)
        }) {
            return Err(format!(
                "{}: missing required measurement {case} ({:?})",
                target.id,
                metric(target, case)
            ));
        }
    }
    for bound in &target.bounds {
        if within_cases(&bound.case, cases)
            && !batch
                .samples
                .iter()
                .any(|sample| sample.id == bound.case && sample.metric == bound.metric)
        {
            return Err(format!(
                "{}: missing required bounded measurement {} ({:?})",
                target.id, bound.case, bound.metric
            ));
        }
    }
    for output in &target.required_outputs {
        if within_cases(&output.case, cases)
            && !batch
                .samples
                .iter()
                .any(|sample| sample.id == output.case && sample.metric == output.metric)
        {
            return Err(format!(
                "{}: missing required output {} ({:?})",
                target.id, output.case, output.metric
            ));
        }
    }
    for sample in &batch.samples {
        if !cases
            .iter()
            .any(|case| sample.id == *case || sample.id.starts_with(&format!("{case}.")))
        {
            return Err(format!(
                "{} emitted an unregistered case {}",
                target.id, sample.id
            ));
        }
    }
    Ok(())
}

pub(super) fn merge(destination: &mut Vec<Sample>, source: Vec<Sample>) {
    for mut sample in source {
        if let Some(previous) = destination
            .iter_mut()
            .find(|previous| previous.id == sample.id && previous.metric == sample.metric)
        {
            previous.values.append(&mut sample.values);
            if sample.inconclusive.is_some() {
                previous.inconclusive = sample.inconclusive;
            }
            if previous.failed.is_none() {
                previous.failed = sample.failed;
            }
        } else {
            destination.push(sample);
        }
    }
}

pub(super) fn apply_limits(target: &BenchmarkTarget, samples: &mut [Sample]) {
    for sample in samples {
        if let Some(bound) = target
            .bounds
            .iter()
            .find(|bound| bound.case == sample.id && bound.metric == sample.metric)
        {
            sample.minimum_limit = bound.minimum;
            sample.absolute_limit = bound.maximum;
        }
    }
}
