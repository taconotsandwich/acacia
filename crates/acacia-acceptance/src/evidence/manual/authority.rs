use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{EvidenceDigest, RunProvenance};

use crate::{AutomationMode, ExecutionTarget, FixtureIdentity, ReviewedFeatureCorpus};

use super::{
    ManualScenarioJudgment, reject_disputed_target, require_exact_fixture_inventory,
    require_nonblank, target_execution_ids,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_payload_inputs(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    target: ExecutionTarget,
    judgments: &mut [ManualScenarioJudgment],
    repository_revision: &str,
    reviewer_identity: &str,
    procedure: &str,
    artifact_locator: &str,
    artifact_media_type: &str,
    artifact_content: &[u8],
    artifact_digest: &EvidenceDigest,
) -> Result<(), String> {
    if target.automation() != AutomationMode::Manual {
        return Err("manual evidence requires a manual execution target".to_owned());
    }
    require_nonblank(repository_revision, "manual repository revision")?;
    require_nonblank(reviewer_identity, "manual reviewer identity assertion")?;
    require_nonblank(procedure, "manual independent-judgment procedure")?;
    require_nonblank(artifact_locator, "manual judgment artifact locator")?;
    require_nonblank(artifact_media_type, "manual judgment artifact media type")?;
    if artifact_content.is_empty() {
        return Err("manual judgment artifact content must not be empty".to_owned());
    }
    if EvidenceDigest::from_bytes(artifact_content) != *artifact_digest {
        return Err("manual judgment artifact digest does not match its exact bytes".to_owned());
    }
    reject_disputed_target(reviewed, target)?;
    let expected = target_execution_ids(reviewed, target)?;
    judgments.sort_by(|left, right| left.execution_id.cmp(&right.execution_id));
    if !judgments
        .windows(2)
        .all(|pair| pair[0].execution_id < pair[1].execution_id)
    {
        return Err("manual judgments contain duplicate execution identities".to_owned());
    }
    let actual = judgments
        .iter()
        .map(|judgment| judgment.execution_id.clone())
        .collect::<Vec<_>>();
    if actual != expected {
        let expected = expected
            .iter()
            .map(ToString::to_string)
            .collect::<BTreeSet<_>>();
        let actual = actual
            .iter()
            .map(ToString::to_string)
            .collect::<BTreeSet<_>>();
        return Err(format!(
            "manual judgments differ from the exact reviewed target inventory; missing={:?}, \
             unexpected={:?}",
            expected.difference(&actual).collect::<Vec<_>>(),
            actual.difference(&expected).collect::<Vec<_>>()
        ));
    }
    require_exact_fixture_inventory(reviewed, fixtures)
}

pub(super) fn validate_provenance_authority(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    target: ExecutionTarget,
    repository_revision: &str,
    payload_digest: &EvidenceDigest,
    provenance: &RunProvenance,
) -> Result<(), String> {
    if provenance.repository().commit().as_str() != repository_revision {
        return Err(
            "manual run provenance repository commit differs from the submission revision"
                .to_owned(),
        );
    }
    let formal_catalog =
        crate::qualification::acceptance_catalog_digest(reviewed, repository_revision, target)
            .map_err(|error| format!("derive manual formal catalog authority: {error}"))?;
    if provenance.catalog_digest() != &formal_catalog {
        return Err(
            "manual run provenance catalog digest differs from the formal target catalog"
                .to_owned(),
        );
    }
    let fixture_digest = crate::fixture_inventory_digest(fixtures)
        .map_err(|error| format!("derive manual fixture authority: {error}"))?;
    require_named_digest(
        provenance.fixture_digests(),
        "fixture-inventory",
        &fixture_digest,
        "fixture inventory",
    )?;
    require_named_digest(
        provenance.log_digests(),
        "acceptance-report",
        payload_digest,
        "canonical payload",
    )
}

fn require_named_digest(
    actual: &[acacia_validation::NamedDigest],
    name: &str,
    digest: &EvidenceDigest,
    field: &str,
) -> Result<(), String> {
    if actual.len() == 1 && actual[0].name() == name && actual[0].digest() == digest {
        Ok(())
    } else {
        Err(format!(
            "manual run provenance must bind exactly one current {field} digest"
        ))
    }
}
