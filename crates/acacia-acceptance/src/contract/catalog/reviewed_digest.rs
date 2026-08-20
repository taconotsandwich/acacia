use std::path::Path;

use acacia_validation::EvidenceDigest;

use super::{FeatureCorpusSnapshot, ScenarioCatalog, ScenarioInputAuthority, ScenarioMetadata};

pub(super) fn reviewed_catalog_digest(
    repository_root: &Path,
    snapshot: &FeatureCorpusSnapshot,
    metadata: &[ScenarioMetadata],
    catalog: &ScenarioCatalog,
) -> Result<EvidenceDigest, String> {
    let mut authority_digests = Vec::new();
    for scenario in metadata {
        let entry = catalog
            .entries
            .iter()
            .find(|entry| entry.scenario_id() == &scenario.scenario_id)
            .ok_or_else(|| {
                format!(
                    "scenario `{}` is absent from the reviewed catalog digest",
                    scenario.scenario_id
                )
            })?;
        let source = snapshot.source(&scenario.source_path).ok_or_else(|| {
            format!(
                "scenario `{}` source is absent from the reviewed catalog digest",
                scenario.scenario_id
            )
        })?;
        let source_path = source
            .source_path
            .strip_prefix(repository_root)
            .map_err(|_| {
                format!(
                    "scenario `{}` source is outside the reviewed catalog repository",
                    scenario.scenario_id
                )
            })?;
        for execution_id in scenario.execution_ids() {
            let authority = entry.evidence_authority(
                execution_id,
                scenario,
                source_path,
                &source.content_digest,
                snapshot.digest(),
            )?;
            authority_digests.push(authority.digest().clone());
        }
    }
    authority_digests.sort();
    let mut encoded = Vec::new();
    push_field(&mut encoded, b"acacia-reviewed-scenario-catalog");
    for digest in &authority_digests {
        push_field(&mut encoded, digest.as_str().as_bytes());
    }
    push_field(
        &mut encoded,
        &(authority_digests.len() as u64).to_be_bytes(),
    );
    let mut input_authorities = catalog.entries.iter().collect::<Vec<_>>();
    input_authorities.sort_by_key(|entry| entry.scenario_id());
    for entry in &input_authorities {
        push_field(&mut encoded, entry.scenario_id().as_str().as_bytes());
        match entry.input_authority() {
            ScenarioInputAuthority::Constructed => {
                push_field(&mut encoded, b"constructed");
                push_field(&mut encoded, b"");
                push_field(&mut encoded, b"");
                push_field(&mut encoded, b"");
            }
            ScenarioInputAuthority::Fixture {
                source_kind,
                name,
                layout,
            } => {
                push_field(&mut encoded, b"fixture");
                push_field(&mut encoded, source_kind.as_str().as_bytes());
                push_field(&mut encoded, name.as_bytes());
                push_field(&mut encoded, layout.as_str().as_bytes());
            }
        }
    }
    push_field(
        &mut encoded,
        &(input_authorities.len() as u64).to_be_bytes(),
    );
    Ok(EvidenceDigest::from_bytes(&encoded))
}

fn push_field(encoded: &mut Vec<u8>, value: &[u8]) {
    encoded.extend_from_slice(&(value.len() as u64).to_be_bytes());
    encoded.extend_from_slice(value);
}

#[cfg(test)]
#[path = "../../tests/contract/catalog/reviewed_digest/mod.rs"]
mod tests;
