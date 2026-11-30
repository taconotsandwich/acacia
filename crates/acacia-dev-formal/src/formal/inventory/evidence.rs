use std::collections::BTreeSet;

use acacia_validation::{CatalogProjection, EvidenceRegistration};

pub(super) fn bound_evidence_registrations(
    projection: &CatalogProjection,
) -> Result<Vec<EvidenceRegistration>, String> {
    let bound_ids = projection
        .verifier_steps()
        .iter()
        .flat_map(|step| step.evidence_ids.iter().cloned())
        .collect::<BTreeSet<_>>();
    bound_ids
        .into_iter()
        .map(|evidence_id| {
            let definition = projection
                .evidence()
                .get(&evidence_id)
                .ok_or_else(|| format!("projected verifier evidence `{evidence_id}` has no catalog definition"))?;
            Ok(EvidenceRegistration::new(
                evidence_id,
                Some(definition.requirement_id.clone()),
            ))
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/formal/inventory/evidence/mod.rs"]
mod tests;
