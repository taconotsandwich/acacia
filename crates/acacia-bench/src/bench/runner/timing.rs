use super::{Batch, BenchmarkTarget, metric, within_cases};

pub(super) fn timing_reason(
    target: &BenchmarkTarget,
    declared: bool,
    current: &Batch,
    reference: Option<&Batch>,
    session: &mut Option<Result<super::super::quiet::Session, String>>,
) -> Option<String> {
    if target.timing_source == acacia_bench::registry::TimingSource::Workload
        || !std::iter::once(current)
            .chain(reference)
            .flat_map(|batch| &batch.samples)
            .any(|sample| sample.metric.quiet())
    {
        return None;
    }
    if !declared {
        return Some("host timing output was not declared before measurement".into());
    }
    if session.is_none() {
        return Some("host timing qualification was not prepared".into());
    }
    quiet_reason(session)
}

fn quiet_reason(
    session: &mut Option<Result<super::super::quiet::Session, String>>,
) -> Option<String> {
    match session.as_mut()? {
        Ok(session) => session.reason(),
        Err(error) => Some(error.clone()),
    }
}

/// Quiet is qualification for relative limits, not permission to run a workload.
/// Available targets still execute without it, and absolute bounds always apply:
/// a busy host can make a speed comparison unfair but cannot excuse a broken
/// allocation budget, missed deadline or incomplete workload. Workload-sourced
/// timing qualifies its own reserved environment instead of this host's CPU use.
pub(super) fn needs_quiet(target: &BenchmarkTarget, cases: &[&str]) -> bool {
    if target.timing_source == acacia_bench::registry::TimingSource::Workload {
        return false;
    }
    target
        .bounds
        .iter()
        .any(|bound| within_cases(&bound.case, cases) && bound.metric.quiet())
        || target
            .required_outputs
            .iter()
            .any(|output| within_cases(&output.case, cases) && output.metric.quiet())
        || cases.iter().any(|case| metric(target, case).quiet())
}
