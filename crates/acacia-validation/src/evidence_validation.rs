use std::collections::BTreeSet;

use crate::{
    MutationSource,
    evidence::{
        EvidenceMapping, EvidenceObservation, NegativeControlEvidence, ObservationVerdict,
        RunIdentity,
    },
    evidence_bundle::EvidenceBundle,
    evidence_digest::{EvidenceDigest, is_well_formed as digest_is_well_formed_local},
    evidence_error::{EvidenceIssue, EvidenceValidationError, ObservationKind, finish_validation},
};

pub(crate) fn validate_bundle(bundle: &EvidenceBundle) -> Result<(), EvidenceValidationError> {
    let mut issues = Vec::new();
    bundle.run.validate_into(&mut issues);
    let mut evidence_ids = BTreeSet::new();
    let mut control_ids = BTreeSet::new();
    let mut mutation_ids = BTreeSet::new();
    for (mapping_index, mapping) in bundle.mappings.iter().enumerate() {
        validate_mapping(mapping, &bundle.run, mapping_index, &mut issues);
        if !evidence_ids.insert(&mapping.evidence_id) {
            issues.push(EvidenceIssue::DuplicateEvidenceId {
                mapping_index,
                evidence_id: mapping.evidence_id.clone(),
            });
        }
        for control in &mapping.negative_controls {
            if !control_ids.insert(&control.id) {
                issues.push(EvidenceIssue::DuplicateNegativeControlId {
                    mapping_index,
                    control_id: control.id.clone(),
                });
            }
            if !mutation_ids.insert(control.mutation.mutation_id()) {
                issues.push(EvidenceIssue::DuplicateMutationId {
                    mapping_index,
                    mutation_id: control.mutation.mutation_id().clone(),
                });
            }
        }
    }
    finish_validation(issues)
}

pub(crate) fn digest_is_well_formed(digest: &EvidenceDigest) -> bool {
    digest_is_well_formed_local(digest)
}

fn validate_mapping(
    mapping: &EvidenceMapping,
    run: &RunIdentity,
    mapping_index: usize,
    issues: &mut Vec<EvidenceIssue>,
) {
    validate_mapping_against_run_id(mapping, &run.id, mapping_index, issues);
    if mapping.environment != run.environment {
        issues.push(EvidenceIssue::MappingEnvironmentMismatch { mapping_index });
    }
    for control in &mapping.negative_controls {
        let source_is_bound = match control.mutation.source() {
            MutationSource::CodeUnderTest(digest) => digest == &run.subject_digest,
            MutationSource::ControlStimulus(stimulus) => stimulus.control_id() == &control.id,
        };
        if !source_is_bound {
            issues.push(EvidenceIssue::MutationSourceMismatch { mapping_index });
        }
    }
}

fn validate_mapping_against_run_id(
    mapping: &EvidenceMapping,
    run_id: &EvidenceDigest,
    mapping_index: usize,
    issues: &mut Vec<EvidenceIssue>,
) {
    validate_digest(
        &mapping.run_id,
        "mapping-run",
        Some(mapping_index),
        None,
        issues,
    );
    if mapping.run_id != *run_id {
        issues.push(EvidenceIssue::MappingRunMismatch { mapping_index });
    }
    if mapping.environment.trim().is_empty() {
        issues.push(EvidenceIssue::MissingMappingField {
            mapping_index,
            field: "environment",
        });
    }
    validate_digest(
        &mapping.evidence_id,
        "evidence",
        Some(mapping_index),
        None,
        issues,
    );
    if digest_is_well_formed(&mapping.evidence_id)
        && mapping.evidence_id != mapping.expected_evidence_id()
    {
        issues.push(EvidenceIssue::EvidenceIdDigestMismatch { mapping_index });
    }
    validate_observation(
        &mapping.observation,
        mapping,
        ObservationVerdict::Validation(mapping.outcome),
        mapping_index,
        ObservationKind::Primary,
        issues,
    );
    if !mapping
        .negative_controls
        .windows(2)
        .all(|pair| pair[0].id < pair[1].id)
    {
        issues.push(EvidenceIssue::NoncanonicalNegativeControlOrder { mapping_index });
    }
    for control in &mapping.negative_controls {
        validate_control(control, mapping, mapping_index, issues);
    }
}

fn validate_control(
    control: &NegativeControlEvidence,
    mapping: &EvidenceMapping,
    mapping_index: usize,
    issues: &mut Vec<EvidenceIssue>,
) {
    if control.mutation.validate().is_err() {
        issues.push(EvidenceIssue::InvalidMutationEvidence { mapping_index });
    }
    validate_digest(
        &control.evidence_id,
        "control-evidence",
        Some(mapping_index),
        Some(ObservationKind::NegativeControl),
        issues,
    );
    validate_digest(
        &control.run_id,
        "control-run",
        Some(mapping_index),
        Some(ObservationKind::NegativeControl),
        issues,
    );
    for (field, matches) in [
        ("evidence_id", control.evidence_id == mapping.evidence_id),
        ("run_id", control.run_id == mapping.run_id),
        (
            "definition_id",
            control.definition_id == mapping.definition_id,
        ),
        (
            "requirement_id",
            control.requirement_id == mapping.requirement_id,
        ),
        ("oracle_id", control.oracle_id == mapping.oracle_id),
        ("environment", control.environment == mapping.environment),
    ] {
        if !matches {
            issues.push(EvidenceIssue::NegativeControlBindingMismatch {
                mapping_index,
                field,
            });
        }
    }
    validate_observation(
        &control.observation,
        mapping,
        ObservationVerdict::NegativeControl {
            id: control.id.clone(),
            outcome: control.outcome,
        },
        mapping_index,
        ObservationKind::NegativeControl,
        issues,
    );
    if control.observation.targets != mapping.observation.targets {
        issues.push(EvidenceIssue::NegativeControlTargetMismatch { mapping_index });
    }
    if control.mutation.oracle_input_digest() != &mapping.observation.digest {
        issues.push(EvidenceIssue::MutationOracleInputMismatch { mapping_index });
    }
    let expected_outcome = match control.mutation.outcome() {
        crate::MutationOutcome::Caught => crate::NegativeControlOutcome::Detected,
        crate::MutationOutcome::Survived => crate::NegativeControlOutcome::Missed,
        crate::MutationOutcome::Timeout | crate::MutationOutcome::Unviable => {
            crate::NegativeControlOutcome::NotRun
        }
    };
    if control.outcome != expected_outcome {
        issues.push(EvidenceIssue::MutationOutcomeMismatch { mapping_index });
    }
}

fn validate_observation(
    observation: &EvidenceObservation,
    mapping: &EvidenceMapping,
    expected_verdict: ObservationVerdict,
    mapping_index: usize,
    kind: ObservationKind,
    issues: &mut Vec<EvidenceIssue>,
) {
    validate_digest(
        &observation.run_id,
        "observation-run",
        Some(mapping_index),
        Some(kind),
        issues,
    );
    for (field, matches) in [
        ("run_id", observation.run_id == mapping.run_id),
        (
            "definition_id",
            observation.definition_id == mapping.definition_id,
        ),
        (
            "requirement_id",
            observation.requirement_id == mapping.requirement_id,
        ),
        ("oracle_id", observation.oracle_id == mapping.oracle_id),
        (
            "environment",
            observation.environment == mapping.environment,
        ),
        ("verdict", observation.verdict == expected_verdict),
    ] {
        if !matches {
            issues.push(EvidenceIssue::ObservationBindingMismatch {
                mapping_index,
                observation: kind,
                field,
            });
        }
    }
    validate_digest(
        &observation.digest,
        "observation",
        Some(mapping_index),
        Some(kind),
        issues,
    );
    if digest_is_well_formed(&observation.digest)
        && observation.digest != observation.expected_digest()
    {
        issues.push(EvidenceIssue::ObservationDigestMismatch {
            mapping_index,
            observation: kind,
        });
    }
    observation
        .artifact
        .validate_into(mapping_index, kind, issues);
    observation
        .targets
        .validate_into(mapping_index, kind, issues);
    if observation.verdict.requires_complete_targets() && !observation.targets.is_complete() {
        issues.push(EvidenceIssue::IncompletePassingTargets {
            mapping_index,
            observation: kind,
            expected: observation.targets.expected_count,
            observed: observation.targets.observed_count,
        });
    }
}

pub(crate) fn validate_digest(
    digest: &EvidenceDigest,
    component: &'static str,
    mapping_index: Option<usize>,
    observation: Option<ObservationKind>,
    issues: &mut Vec<EvidenceIssue>,
) {
    if !digest_is_well_formed(digest) {
        issues.push(EvidenceIssue::InvalidDigest {
            component,
            mapping_index,
            observation,
        });
    }
}
