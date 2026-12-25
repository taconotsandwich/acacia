//! Baselines are deliberate snapshots, promoted with
//! `just bench compare [SET|TARGET] --baseline NAME --set-baseline --reason TEXT`,
//! or measured and promoted at once with `just bench record`.
//! Promotion reads the namespace's latest run; it requires a nonempty reason,
//! at least one completed measurement, sample-to-target identities, and a source
//! digest matching the current worktree. The digest includes the worktree path,
//! tracked and nonignored untracked file paths, contents and Unix permissions.
//! Editing, adding or deleting source therefore makes that run stale: build/run
//! the current source before comparing or promoting it. Committing unchanged
//! contents alone does not change the digest.
//!
//! Promotion keeps only conclusive samples and their target programs/environment;
//! unavailable or noisy measurements retain absence reasons. Conclusive relative
//! regressions can be accepted deliberately with the recorded reason. A workload
//! failure or absolute-bound breach excludes its whole target and returns an error even
//! though other usable targets are saved. A partial baseline can be extended by
//! running without `--baseline`, then promoting again. The new reason and the ten
//! most recent prior reasons are retained, and inputs are pinned in shared storage.
//!
//! A named baseline stays the chosen reference until explicitly replaced. Source
//! changes invalidate current preparations/results, not the frozen old reference:
//! `run --baseline NAME` can execute its retained binary beside the new candidate.
//! Relative comparisons require matching metric identity and a compatible recorded
//! environment; paired metrics require a freshly paired run for that same name.
//! Missing, noisy or incompatible measurements are inconclusive; absolute bounds
//! and workload failures still apply. This prevents stale results from becoming a
//! new baseline while preserving the old implementation needed for comparison.

use super::*;

pub(super) fn set_baseline(home: &Path, path: &Path, mut run: Run, reason: &str) -> Result<(), String> {
    if reason.trim().is_empty() {
        return Err("baseline reason must not be empty".into());
    }
    let mut failed_targets = BTreeMap::new();
    for sample in &run.samples {
        let reason = match super::super::metrics::absolute(sample)? {
            Some(Verdict::Failed(reason)) => Some(reason),
            Some(Verdict::Regression) => Some(format!(
                "limit breached for {} ({:?}); minimum={:?}, maximum={:?}",
                sample.id, sample.metric, sample.minimum_limit, sample.absolute_limit
            )),
            _ => None,
        };
        if let Some(reason) = reason {
            failed_targets.insert(run.sample_targets[&sample.id].clone(), reason);
        }
    }
    let had_failures = !failed_targets.is_empty();
    let mut conclusive = Vec::new();
    for sample in &run.samples {
        let omitted = if let Some(reason) = failed_targets.get(&run.sample_targets[&sample.id]) {
            Some(reason.clone())
        } else {
            match super::super::metrics::compare(sample, sample)? {
                Verdict::Pass => {
                    conclusive.push(sample.clone());
                    None
                }
                Verdict::Inconclusive(reason) => Some(reason),
                Verdict::Regression | Verdict::Failed(_) => {
                    unreachable!("failures and bounds checked above")
                }
            }
        };
        if let Some(reason) = omitted {
            run.absent.insert(format!("{}:{:?}", sample.id, sample.metric), reason);
        }
    }
    for (sample, reason) in &run.absent {
        println!("ABSENT {sample}: {reason}");
    }
    run.samples = conclusive;
    let targets: std::collections::BTreeSet<_> = run
        .samples
        .iter()
        .filter_map(|sample| run.sample_targets.get(&sample.id))
        .cloned()
        .collect();
    run.artifact
        .programs
        .retain(|program| targets.contains(&program.target));
    run.artifact.fingerprint.retain(|key, _| {
        !["runtime.", "tool.", "capability."]
            .iter()
            .any(|prefix| key.starts_with(prefix))
            || targets.iter().any(|target| owned_field(key, target))
    });
    run.reference = None;
    let _shared = namespace::reserve_shared(&namespace::global(home))?;
    let destination = namespace::global(home).join("baseline-inputs").join(&run.artifact.id);
    super::super::prepare::cache::pin_at(&mut run.artifact, &destination)?;
    write(
        path,
        &Baseline {
            history: {
                let mut history = if path.is_file() {
                    let old: Baseline = read(path)?;
                    let mut history = old.history;
                    history.push((old.recorded_at, old.reason));
                    history
                } else {
                    Vec::new()
                };
                if history.len() > 10 {
                    history.drain(..history.len() - 10);
                }
                history
            },
            reason: reason.to_owned(),
            recorded_at: identity(),
            run,
        },
    )?;
    drop(_shared);
    retention::prune(home)?;
    println!("BASELINE {} reason={reason}", path.display());
    if had_failures {
        return Err(
            "benchmark workload failed or absolute limit breached; affected targets recorded as absent in baseline"
                .into(),
        );
    }
    Ok(())
}

pub(in crate::bench) fn missing_reason(run: &Run, sample: &Sample) -> String {
    let reason = run.absent.iter().find_map(|(key, reason)| {
        let (case, metric) = key.rsplit_once(':')?;
        (metric == sample.metric.as_str() && super::super::registry::within_cases(&sample.id, &[case]))
            .then_some(reason.as_str())
    });
    let detail = reason.map_or(String::new(), |reason| format!(": {reason}"));
    format!(
        "no baseline yet for {} ({:?}){detail}; re-run without --baseline, then set the baseline",
        sample.id, sample.metric
    )
}
