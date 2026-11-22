use super::*;

pub(super) fn qualify_context(
    target: &BenchmarkTarget,
    baseline: Option<&Artifact>,
    current: &mut Batch,
    previous: Option<&mut Batch>,
) -> Option<String> {
    let observed = |batch: &Batch| Artifact {
        id: String::new(),
        directory: Default::default(),
        provenance: String::new(),
        programs: Vec::new(),
        fingerprint: batch
            .context
            .iter()
            .map(|(key, value)| {
                (
                    format!("{}{key}", storage::target_prefix("runtime", &target.id)),
                    value.clone(),
                )
            })
            .collect(),
    };
    let candidate = observed(current);
    let reason = baseline
        .and_then(|baseline| {
            let mut expected = observed(&Batch::default());
            let prefix = storage::target_prefix("runtime", &target.id);
            expected.fingerprint = baseline
                .fingerprint
                .iter()
                .filter(|(key, _)| key.starts_with(&prefix))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            storage::environment_difference(&candidate, &expected, &target.id, true)
        })
        .or_else(|| {
            previous.as_ref().and_then(|batch| {
                storage::environment_difference(&candidate, &observed(batch), &target.id, true)
            })
        });
    if let Some(reason) = &reason {
        for batch in std::iter::once(current).chain(previous) {
            for sample in &mut batch.samples {
                sample.inconclusive.get_or_insert_with(|| reason.clone());
            }
        }
    }
    reason
}
