pub(super) use acacia_bench::registry::Metric;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Sample {
    pub id: String,
    pub metric: Metric,
    pub values: Vec<f64>,
    pub absolute_limit: Option<f64>,
    pub minimum_limit: Option<f64>,
    pub inconclusive: Option<String>,
    pub failed: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    Pass,
    Regression,
    Failed(String),
    Inconclusive(String),
}

pub(super) fn absolute(sample: &Sample) -> Result<Option<Verdict>, String> {
    if let Some(reason) = &sample.failed {
        return Ok(Some(Verdict::Failed(reason.clone())));
    }
    if sample.values.iter().any(|value| !value.is_finite() || *value < 0.0) {
        return Err(format!("{}: negative or nonfinite samples", sample.id));
    }
    if sample
        .absolute_limit
        .is_some_and(|limit| sample.values.iter().any(|value| *value > limit))
        || sample
            .minimum_limit
            .is_some_and(|limit| sample.values.iter().any(|value| *value < limit))
    {
        return Ok(Some(Verdict::Regression));
    }
    Ok(None)
}

pub(super) fn compare(baseline: &Sample, current: &Sample) -> Result<Verdict, String> {
    if baseline.id != current.id || baseline.metric != current.metric {
        return Err("measurement identity or unit differs from baseline".into());
    }
    if let Some(verdict) = absolute(current)? {
        return Ok(verdict);
    }
    for sample in [baseline, current] {
        if sample.failed.is_some() {
            return Ok(Verdict::Inconclusive("reference workload failed".into()));
        }
        if let Some(reason) = &sample.inconclusive {
            return Ok(Verdict::Inconclusive(reason.clone()));
        }
        if sample.values.is_empty() || sample.values.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err(format!("{}: empty, negative or nonfinite samples", sample.id));
        }
    }
    let same_meaning = baseline.metric.definition().map(|metric| metric.meaning)
        == current.metric.definition().map(|metric| metric.meaning);
    if !same_meaning
        || (baseline.metric.unit() != current.metric.unit() && !current.metric.time() && !current.metric.instructions())
    {
        return Ok(Verdict::Inconclusive(format!(
            "{}: metric units cannot be compared: baseline={:?}, current={:?}",
            current.id,
            baseline.metric.unit(),
            current.metric.unit()
        )));
    }
    let mut normalized = baseline.clone();
    let factor = current.metric.scale() / baseline.metric.scale();
    for value in &mut normalized.values {
        *value /= factor;
    }
    let baseline = &normalized;
    let definition = current
        .metric
        .definition()
        .ok_or_else(|| format!("{}: unresolved metric {}", current.id, current.metric))?;
    let threshold = definition.relative_threshold;
    let higher = definition.direction == acacia_bench::registry::Direction::Higher;
    if current.metric.paired() {
        if baseline.values.len() < definition.minimum_repeats || current.values.len() < definition.minimum_repeats {
            return Ok(Verdict::Inconclusive(format!(
                "need at least {} independent repeats",
                definition.minimum_repeats
            )));
        }
        if baseline.values.len() != current.values.len() {
            return Ok(Verdict::Inconclusive(
                "time comparisons require the same number of paired repeats".into(),
            ));
        }
        let (before, before_error) = confidence(&baseline.values);
        let (after, after_error) = confidence(&current.values);
        if definition
            .noise
            .is_some_and(|noise| before_error > before * noise || after_error > after * noise)
        {
            return Ok(Verdict::Inconclusive(format!(
                "95% confidence half-width exceeds metric noise limit {:?}",
                definition.noise
            )));
        }
        let paired_changes = baseline
            .values
            .iter()
            .zip(&current.values)
            .map(|(before, after)| {
                if higher {
                    before * (1.0 - threshold) - after
                } else {
                    after - before * (1.0 + threshold)
                }
            })
            .collect::<Vec<_>>();
        let (change, error) = confidence(&paired_changes);
        if change - error > 0.0 {
            Ok(Verdict::Regression)
        } else if change + error <= 0.0 {
            Ok(Verdict::Pass)
        } else {
            Ok(Verdict::Inconclusive(format!(
                "paired confidence overlaps regression boundary {}",
                before * (1.0 + threshold)
            )))
        }
    } else {
        let before = median(&baseline.values);
        let after = median(&current.values);
        if let Some(noise) = definition.noise {
            for sample in [baseline, current] {
                let mid = median(&sample.values);
                if sample.values.iter().any(|v| (*v - mid).abs() > mid * noise) {
                    return Ok(Verdict::Inconclusive(format!(
                        "{} variation exceeds {}%",
                        current.metric,
                        noise * 100.0
                    )));
                }
            }
        }
        Ok(
            if if higher {
                after < before * (1.0 - threshold)
            } else {
                after > before * (1.0 + threshold)
            } {
                Verdict::Regression
            } else {
                Verdict::Pass
            },
        )
    }
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

/// The line that reports what a sample measured: its median, its extremes
/// and the number of repeats. `None` for a sample without values.
pub(super) fn value_line(sample: &Sample) -> Option<String> {
    let least = sample.values.iter().copied().reduce(f64::min)?;
    let most = sample.values.iter().copied().fold(least, f64::max);
    Some(format!(
        "VALUE {} ({}) median={} min={least} max={most} n={}",
        sample.id,
        sample.metric,
        median(&sample.values),
        sample.values.len()
    ))
}

/// The medians a verdict rests on, as the tail of its line: the current one
/// and, with a reference, the reference one in the current metric's scale and
/// the change between them. Empty for a sample without values.
pub(super) fn movement(reference: Option<&Sample>, current: &Sample) -> String {
    if current.values.is_empty() {
        return String::new();
    }
    let after = median(&current.values);
    let Some(reference) = reference.filter(|reference| !reference.values.is_empty()) else {
        return format!(" current={after}");
    };
    let before = median(&reference.values) * reference.metric.scale() / current.metric.scale();
    if before > 0.0 {
        format!(
            " baseline={before} current={after} change={:+.2}%",
            (after - before) / before * 100.0
        )
    } else {
        format!(" baseline={before} current={after}")
    }
}

fn confidence(values: &[f64]) -> (f64, f64) {
    let count = values.len() as f64;
    let mean = values.iter().sum::<f64>() / count;
    let variance = values.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / (count - 1.0);
    // Conservative Student-t bound for every supported repeat count (>=5).
    (mean, 2.776 * (variance / count).sqrt())
}

#[cfg(test)]
#[path = "../tests/bench/metrics.rs"]
mod tests;
