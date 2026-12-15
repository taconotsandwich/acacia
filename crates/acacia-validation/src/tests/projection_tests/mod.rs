use std::collections::BTreeMap;

use crate::{
    ActionBinding, ActionDisposition, CatalogCompleteness, CatalogProjection, EvidenceDefinitionId, MutationId,
    NegativeControl, NegativeControlId, Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength,
    ProjectionBindingKind, ProjectionBuildError, ProjectionCacheError, ProjectionInput, ProjectionInputKind,
    RequiredEvidence, Requirement, RequirementCriticality, RequirementId, SourceAuthority, SourceDisposition,
    SourceProvenance, SourceUse, ValidationCatalog, VerificationBoundary, VerifierCommand, VerifierStepBinding,
};

const STEP_ID: &str = "fast.runtime-contract";

#[test]
fn projection_derives_verifier_and_action_coverage_from_catalog_evidence() {
    let catalog = catalog();
    let projection = CatalogProjection::build(&catalog, vec![step_binding()], vec![action_binding()]).unwrap();
    let host_id = evidence_id("evidence.runtime.host");
    let host = &projection.evidence()[&host_id];
    assert_eq!(host.requirement_id, requirement_id());
    assert_eq!(host.oracle_id, oracle_id("runtime-reference"));
    assert_eq!(host.environment, "host");
    assert!(host.required);
    assert!(host.policy_digest.starts_with("sha256:"));

    let step = projection.verifier_step(STEP_ID).unwrap();
    assert_eq!(
        step.evidence_ids,
        vec![
            evidence_id("evidence.runtime.host"),
            evidence_id("evidence.runtime.loopback"),
        ]
    );
    assert_eq!(
        step.inputs.iter().map(|input| input.name.as_str()).collect::<Vec<_>>(),
        vec!["fixture", "source"]
    );
    projection.require_reusable_cache(&step.cache_record()).unwrap();

    let action = projection.action("runtime.enter-play").unwrap();
    assert_eq!(action.disposition, ActionDisposition::Covered);
    assert_eq!(action.evidence_ids, vec![evidence_id("evidence.runtime.host")]);
    assert_eq!(action.requirement_ids, vec![requirement_id()]);
}

#[test]
fn verifier_steps_cannot_reference_unknown_evidence() {
    let mut step = step_binding();
    let unknown = evidence_id("evidence.runtime.unknown");
    step.evidence_ids = vec![unknown.clone()];

    let error = CatalogProjection::build(&catalog(), vec![step], vec![]).unwrap_err();
    assert!(matches!(
        error,
        ProjectionBuildError::UnknownEvidence {
            kind: ProjectionBindingKind::VerifierStep,
            id,
            evidence_id,
        } if id == STEP_ID && evidence_id == unknown
    ));
}

#[test]
fn actions_cannot_reference_unknown_evidence() {
    let unknown = evidence_id("evidence.action.unknown");
    let action = ActionBinding {
        action_id: "runtime.enter-play".to_owned(),
        disposition: ActionDisposition::Covered,
        evidence_ids: vec![unknown.clone()],
    };

    let error = CatalogProjection::build(&catalog(), vec![step_binding()], vec![action]).unwrap_err();
    assert!(matches!(
        error,
        ProjectionBuildError::UnknownEvidence {
            kind: ProjectionBindingKind::Action,
            id,
            evidence_id,
        } if id == "runtime.enter-play" && evidence_id == unknown
    ));
}

#[test]
fn deferred_and_not_implemented_actions_remain_explicit_without_fake_evidence() {
    let actions = vec![
        ActionBinding {
            action_id: "runtime.deferred".to_owned(),
            disposition: ActionDisposition::Deferred,
            evidence_ids: Vec::new(),
        },
        ActionBinding {
            action_id: "runtime.not-implemented".to_owned(),
            disposition: ActionDisposition::NotImplemented,
            evidence_ids: Vec::new(),
        },
    ];
    let projection = CatalogProjection::build(&catalog(), vec![step_binding()], actions).unwrap();
    assert_eq!(
        projection.action("runtime.deferred").unwrap().disposition,
        ActionDisposition::Deferred
    );
    assert_eq!(
        projection.action("runtime.not-implemented").unwrap().disposition,
        ActionDisposition::NotImplemented
    );
    assert!(projection.action("runtime.deferred").unwrap().evidence_ids.is_empty());
}

#[test]
fn not_implemented_action_cannot_claim_neighboring_evidence() {
    let action = ActionBinding {
        action_id: "runtime.not-implemented".to_owned(),
        disposition: ActionDisposition::NotImplemented,
        evidence_ids: vec![evidence_id("evidence.runtime.host")],
    };
    let error = CatalogProjection::build(&catalog(), vec![step_binding()], vec![action]).unwrap_err();
    assert!(matches!(
        error,
        ProjectionBuildError::ActionDispositionEvidenceMismatch {
            action_id,
            disposition: ActionDisposition::NotImplemented,
        } if action_id == "runtime.not-implemented"
    ));
}

#[test]
fn covered_action_cannot_claim_optional_unexecuted_evidence() {
    let mut catalog = catalog();
    catalog.requirements[0].evidence[1].required = false;
    let step = VerifierStepBinding {
        evidence_ids: vec![evidence_id("evidence.runtime.host")],
        ..step_binding()
    };
    let action = ActionBinding {
        action_id: "runtime.enter-play".to_owned(),
        disposition: ActionDisposition::Covered,
        evidence_ids: vec![evidence_id("evidence.runtime.loopback")],
    };

    let error = CatalogProjection::build(&catalog, vec![step], vec![action]).unwrap_err();
    assert!(matches!(
        error,
        ProjectionBuildError::CoveredActionEvidenceUnbound {
            action_id,
            evidence_id: unbound,
        } if action_id == "runtime.enter-play" && unbound == evidence_id("evidence.runtime.loopback")
    ));
}

#[test]
fn duplicate_commands_are_rejected_even_when_they_claim_different_evidence() {
    let first = VerifierStepBinding {
        evidence_ids: vec![evidence_id("evidence.runtime.host")],
        ..step_binding()
    };
    let second = VerifierStepBinding {
        step_id: "full.runtime-contract".to_owned(),
        evidence_ids: vec![evidence_id("evidence.runtime.loopback")],
        ..step_binding()
    };

    let error = CatalogProjection::build(&catalog(), vec![first, second], vec![]).unwrap_err();
    assert!(matches!(
        error,
        ProjectionBuildError::DuplicateCommand {
            first_step_id,
            duplicate_step_id,
        } if first_step_id == STEP_ID && duplicate_step_id == "full.runtime-contract"
    ));
}

#[test]
fn identical_commands_with_distinct_canonical_inputs_are_distinct_executions() {
    let first = VerifierStepBinding {
        evidence_ids: vec![evidence_id("evidence.runtime.host")],
        ..step_binding()
    };
    let mut second = VerifierStepBinding {
        step_id: "full.runtime-contract".to_owned(),
        evidence_ids: vec![evidence_id("evidence.runtime.loopback")],
        ..step_binding()
    };
    second
        .inputs
        .iter_mut()
        .find(|input| input.name == "fixture")
        .unwrap()
        .digest = digest('c');

    let projection = CatalogProjection::build(&catalog(), vec![first, second], vec![]).unwrap();
    assert_ne!(
        projection.verifier_step(STEP_ID).unwrap().cache_fingerprint,
        projection
            .verifier_step("full.runtime-contract")
            .unwrap()
            .cache_fingerprint
    );
}

#[test]
fn consumer_policy_inputs_cannot_disguise_a_duplicate_execution() {
    let mut first = VerifierStepBinding {
        evidence_ids: vec![evidence_id("evidence.runtime.host")],
        ..step_binding()
    };
    for input in &mut first.inputs {
        input.kind = ProjectionInputKind::Policy;
    }
    let mut second = VerifierStepBinding {
        step_id: "full.runtime-contract".to_owned(),
        evidence_ids: vec![evidence_id("evidence.runtime.loopback")],
        ..step_binding()
    };
    for input in &mut second.inputs {
        input.kind = ProjectionInputKind::Policy;
        input.digest = digest('d');
    }

    let error = CatalogProjection::build(&catalog(), vec![first, second], vec![]).unwrap_err();
    assert!(matches!(
        error,
        ProjectionBuildError::DuplicateCommand {
            first_step_id,
            duplicate_step_id,
        } if first_step_id == STEP_ID && duplicate_step_id == "full.runtime-contract"
    ));
}

#[test]
fn oracle_policy_changes_reject_previously_recorded_cache_evidence() {
    let initial = CatalogProjection::build(&catalog(), vec![step_binding()], vec![]).unwrap();
    let record = initial.verifier_step(STEP_ID).unwrap().cache_record();
    let initial_policy = initial.evidence()[&evidence_id("evidence.runtime.host")]
        .policy_digest
        .clone();

    let mut changed_catalog = catalog();
    changed_catalog.requirements[0].oracles[0].description =
        "A separately derived state machine with stricter transition checks.".to_owned();
    let changed = CatalogProjection::build(&changed_catalog, vec![step_binding()], vec![]).unwrap();
    assert_ne!(
        changed.evidence()[&evidence_id("evidence.runtime.host")].policy_digest,
        initial_policy
    );
    assert!(matches!(
        changed.require_reusable_cache(&record),
        Err(ProjectionCacheError::Stale { step_id, .. }) if step_id == STEP_ID
    ));
}

#[test]
fn negative_control_policy_is_bound_into_projected_evidence() {
    let mut initial_catalog = catalog();
    initial_catalog.requirements[0].negative_controls.push(NegativeControl {
        id: NegativeControlId::parse("runtime.illegal-transition").unwrap(),
        oracle_id: oracle_id("runtime-reference"),
        mutation_id: MutationId::parse("runtime.inject-illegal-transition").unwrap(),
        mutation: "Inject a transition forbidden by the reference model.".to_owned(),
        expected_detection: "The reference model rejects the transition.".to_owned(),
    });
    let initial = CatalogProjection::build(&initial_catalog, vec![step_binding()], vec![]).unwrap();
    let initial_policy = initial.evidence()[&evidence_id("evidence.runtime.host")]
        .policy_digest
        .clone();

    let mut changed_catalog = initial_catalog;
    changed_catalog.requirements[0].negative_controls[0].expected_detection =
        "The reference model rejects before committing state.".to_owned();
    let changed = CatalogProjection::build(&changed_catalog, vec![step_binding()], vec![]).unwrap();
    assert_ne!(
        changed.evidence()[&evidence_id("evidence.runtime.host")].policy_digest,
        initial_policy
    );
}

#[test]
fn input_digest_changes_reject_previously_recorded_cache_evidence() {
    let initial = CatalogProjection::build(&catalog(), vec![step_binding()], vec![]).unwrap();
    let record = initial.verifier_step(STEP_ID).unwrap().cache_record();
    let mut changed_step = step_binding();
    changed_step
        .inputs
        .iter_mut()
        .find(|input| input.name == "source")
        .unwrap()
        .digest = digest('c');
    let changed = CatalogProjection::build(&catalog(), vec![changed_step], vec![]).unwrap();

    assert!(matches!(
        changed.require_reusable_cache(&record),
        Err(ProjectionCacheError::Stale { step_id, .. }) if step_id == STEP_ID
    ));
}

#[test]
fn reference_order_does_not_create_a_false_cache_miss() {
    let initial = CatalogProjection::build(&catalog(), vec![step_binding()], vec![]).unwrap();
    let record = initial.verifier_step(STEP_ID).unwrap().cache_record();
    let mut reordered = step_binding();
    reordered.evidence_ids.reverse();
    reordered.inputs.reverse();
    let reordered_projection = CatalogProjection::build(&catalog(), vec![reordered], vec![]).unwrap();

    reordered_projection.require_reusable_cache(&record).unwrap();
}

#[test]
fn every_required_catalog_evidence_definition_needs_an_executing_step() {
    let step = VerifierStepBinding {
        evidence_ids: vec![evidence_id("evidence.runtime.host")],
        ..step_binding()
    };

    let error = CatalogProjection::build(&catalog(), vec![step], vec![]).unwrap_err();
    assert!(matches!(
        error,
        ProjectionBuildError::UnboundRequiredEvidence(id) if id == evidence_id("evidence.runtime.loopback")
    ));
}

fn catalog() -> ValidationCatalog {
    ValidationCatalog {
        scope: "projection tests".to_owned(),
        completeness: CatalogCompleteness::Partial {
            rationale: "focused projection fixture".to_owned(),
            omitted_scopes: vec!["unrelated product requirements".to_owned()],
        },
        requirements: vec![Requirement {
            id: requirement_id(),
            statement: "Runtime transitions follow the independently modeled state machine.".to_owned(),
            criticality: RequirementCriticality::Required,
            sources: vec![SourceProvenance {
                origin: "repository".to_owned(),
                revision: "projection-fixture".to_owned(),
                document: "runtime-contract.md".to_owned(),
                locator: "runtime transitions".to_owned(),
                authority: SourceAuthority::RepositoryContract,
                source_use: SourceUse::Normative,
                disposition: SourceDisposition::Accepted,
            }],
            oracles: vec![Oracle {
                id: oracle_id("runtime-reference"),
                class: OracleClass::StateTransition,
                independence: OracleIndependence::IndependentlyDerived,
                strength: OracleStrength::Independent,
                boundary: VerificationBoundary::IndependentReference,
                description: "A separately derived runtime transition model.".to_owned(),
            }],
            evidence: vec![
                RequiredEvidence {
                    id: evidence_id("evidence.runtime.host"),
                    oracle_id: oracle_id("runtime-reference"),
                    environment: "host".to_owned(),
                    required: true,
                },
                RequiredEvidence {
                    id: evidence_id("evidence.runtime.loopback"),
                    oracle_id: oracle_id("runtime-reference"),
                    environment: "seeded-loopback".to_owned(),
                    required: true,
                },
            ],
            negative_controls: Vec::new(),
        }],
    }
}

fn step_binding() -> VerifierStepBinding {
    VerifierStepBinding {
        step_id: STEP_ID.to_owned(),
        command: VerifierCommand {
            program: "cargo".to_owned(),
            args: vec![
                "test".to_owned(),
                "-p".to_owned(),
                "acacia-runtime".to_owned(),
                "--test".to_owned(),
                "runtime_contract".to_owned(),
            ],
            environment: BTreeMap::from([("RUST_TEST_THREADS".to_owned(), "1".to_owned())]),
            working_directory: ".".to_owned(),
        },
        evidence_ids: vec![
            evidence_id("evidence.runtime.loopback"),
            evidence_id("evidence.runtime.host"),
        ],
        inputs: vec![
            ProjectionInput {
                kind: ProjectionInputKind::Execution,
                name: "source".to_owned(),
                digest: digest('a'),
            },
            ProjectionInput {
                kind: ProjectionInputKind::Execution,
                name: "fixture".to_owned(),
                digest: digest('b'),
            },
        ],
    }
}

fn action_binding() -> ActionBinding {
    ActionBinding {
        action_id: "runtime.enter-play".to_owned(),
        disposition: ActionDisposition::Covered,
        evidence_ids: vec![evidence_id("evidence.runtime.host")],
    }
}

fn requirement_id() -> RequirementId {
    RequirementId::parse("ac.runtime.transitions").unwrap()
}

fn evidence_id(value: &str) -> EvidenceDefinitionId {
    EvidenceDefinitionId::parse(value).unwrap()
}

fn oracle_id(value: &str) -> OracleId {
    OracleId::parse(value).unwrap()
}

fn digest(hex: char) -> String {
    format!("sha256:{}", hex.to_string().repeat(64))
}

#[test]
fn projection_rejects_short_hex_input_digest_and_formats_binding_kinds() {
    let mut step = step_binding();
    step.inputs[0].digest = "sha256:deadbeef".to_owned();
    let err = CatalogProjection::build(&catalog(), vec![step], vec![action_binding()]).unwrap_err();
    assert!(matches!(err, ProjectionBuildError::InvalidInput { .. }));

    let step_err = ProjectionBuildError::InvalidBindingId {
        kind: ProjectionBindingKind::VerifierStep,
        id: "x".to_owned(),
    };
    let action_err = ProjectionBuildError::InvalidBindingId {
        kind: ProjectionBindingKind::Action,
        id: "x".to_owned(),
    };
    assert_eq!(step_err.to_string(), "invalid verifier step ID `x`");
    assert_eq!(action_err.to_string(), "invalid action ID `x`");
}

#[test]
fn projection_serialization_error_exposes_serde_json_source() {
    struct FailingSerialize;

    impl serde::Serialize for FailingSerialize {
        fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("unserializable projection payload"))
        }
    }

    let error = crate::projection::digest_serialized("acacia-validation-test", &FailingSerialize).unwrap_err();
    assert!(matches!(error, ProjectionBuildError::Serialization(_)));
    assert!(
        std::error::Error::source(&error)
            .and_then(|source| source.downcast_ref::<serde_json::Error>())
            .is_some()
    );
}
