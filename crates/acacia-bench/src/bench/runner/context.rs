use super::*;
use std::collections::BTreeSet;

pub(super) fn qualify_context(
    target: &BenchmarkTarget,
    baseline: Option<&Artifact>,
    current: &mut Batch,
    previous: Option<&mut Batch>,
) -> Result<(), String> {
    let prefix = super::storage::target_prefix("runtime", &target.id);
    let fields: BTreeSet<_> = current
        .context
        .keys()
        .chain(
            previous
                .as_ref()
                .into_iter()
                .flat_map(|batch| batch.context.keys()),
        )
        .cloned()
        .chain(
            baseline
                .into_iter()
                .flat_map(|artifact| artifact.fingerprint.keys())
                .filter_map(|field| field.strip_prefix(&prefix).map(str::to_owned)),
        )
        .collect();
    let mut missing = Vec::new();
    for field in fields {
        let candidate = current.context.get(&field);
        if let Some(artifact) = baseline {
            let expected = artifact.fingerprint.get(&format!("{prefix}{field}"));
            match (candidate, expected) {
                (Some(candidate), Some(expected)) if candidate != expected => {
                    return Err(format!(
                        "{}: runtime context differs from baseline at {field}",
                        target.id
                    ));
                }
                (None, _) | (_, None) => missing.push(field.clone()),
                _ => {}
            }
        }
        if let Some(reference) = &previous {
            match (candidate, reference.context.get(&field)) {
                (Some(candidate), Some(reference)) if candidate != reference => {
                    return Err(format!(
                        "{}: paired runtime context differs at {field}",
                        target.id
                    ));
                }
                (None, _) | (_, None) => missing.push(field),
                _ => {}
            }
        }
    }
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        let reason = format!(
            "runtime context missing for {}: {}",
            target.id,
            missing.join(", ")
        );
        for sample in &mut current.samples {
            sample.inconclusive.get_or_insert_with(|| reason.clone());
        }
        if let Some(previous) = previous {
            for sample in &mut previous.samples {
                sample.inconclusive.get_or_insert_with(|| reason.clone());
            }
        }
    }
    Ok(())
}
