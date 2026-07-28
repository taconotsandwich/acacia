use super::*;
use crate::{
    CatalogCompleteness, MutationId, NegativeControl, NegativeControlId, Oracle, OracleClass,
    OracleId, OracleIndependence, OracleStrength, RequiredEvidence, Requirement,
    RequirementCriticality, SourceAuthority, SourceDisposition, SourceProvenance, SourceUse,
    ValidationCatalog, VerificationBoundary,
};

fn requirement_id(value: &str) -> RequirementId {
    RequirementId::parse(value).unwrap()
}

fn evidence_id(value: &str) -> EvidenceDefinitionId {
    EvidenceDefinitionId::parse(value).unwrap()
}

fn oracle_id(value: &str) -> OracleId {
    OracleId::parse(value).unwrap()
}

fn source(disposition: SourceDisposition) -> SourceProvenance {
    SourceProvenance {
        origin: "repository".to_owned(),
        revision: "0123456789abcdef".to_owned(),
        document: "requirements.toml".to_owned(),
        locator: "requirement".to_owned(),
        authority: SourceAuthority::RepositoryContract,
        source_use: SourceUse::Normative,
        disposition,
    }
}

fn oracle(
    id: &str,
    class: OracleClass,
    independence: OracleIndependence,
    boundary: VerificationBoundary,
) -> Oracle {
    Oracle {
        id: oracle_id(id),
        class,
        independence,
        strength: if independence.is_independent() {
            OracleStrength::Independent
        } else {
            OracleStrength::Behavioral
        },
        boundary,
        description: format!("{id} oracle"),
    }
}

fn requirement(id: &str, criticality: RequirementCriticality, oracle: Oracle) -> Requirement {
    let requirement_id = requirement_id(id);
    let definition_id = evidence_id(&format!("evidence.{id}"));
    let oracle_id = oracle.id.clone();
    Requirement {
        id: requirement_id,
        statement: format!("{id} behavior"),
        criticality,
        sources: vec![source(SourceDisposition::Accepted)],
        oracles: vec![oracle],
        evidence: vec![RequiredEvidence {
            id: definition_id,
            oracle_id: oracle_id.clone(),
            environment: "host".to_owned(),
            required: true,
        }],
        negative_controls: if criticality == RequirementCriticality::Critical {
            vec![NegativeControl {
                id: NegativeControlId::parse(format!("known-bad.{id}")).unwrap(),
                oracle_id: oracle_id.clone(),
                mutation_id: MutationId::parse(format!("mutation.{id}")).unwrap(),
                mutation: "invert the observation".to_owned(),
                expected_detection: "the oracle rejects it".to_owned(),
            }]
        } else {
            Vec::new()
        },
    }
}

fn catalog(requirements: Vec<Requirement>) -> ValidationCatalog {
    let expected_requirement_ids = requirements
        .iter()
        .map(|requirement| requirement.id.clone())
        .collect();
    ValidationCatalog {
        scope: "completeness fixture".to_owned(),
        completeness: CatalogCompleteness::Complete {
            inventory: crate::RequirementInventory {
                provenance: source(SourceDisposition::Accepted),
                expected_requirement_ids,
            },
        },
        requirements,
    }
}

fn definition(requirement: &Requirement) -> EvidenceDefinitionId {
    requirement.evidence[0].id.clone()
}

fn package(name: &str) -> WorkspaceSubject {
    WorkspaceSubject::crate_package(name).unwrap()
}

fn target(package: &str, name: &str) -> WorkspaceSubject {
    WorkspaceSubject::target(package, name, "test", "integration-test").unwrap()
}

fn configuration(package: &str, target: &str, name: &str) -> ConfigurationIdentity {
    ConfigurationIdentity::new(package, target, name).unwrap()
}

#[test]
fn complete_inventory_has_no_diagnostics() {
    let requirement = requirement(
        "runtime.play.mode",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::StateTransition,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let definition = definition(&requirement);
    let requirement_id = requirement.id.clone();
    let crate_subject = package("acacia-runtime");
    let target_subject = target("acacia-runtime", "runtime-contract");
    let inventory = CompletenessInventory::new(
        vec![crate_subject.clone(), target_subject.clone()],
        vec![
            CoverageMapping::new(crate_subject, vec![definition.clone()]),
            CoverageMapping::new(target_subject, vec![definition.clone()]),
        ],
        vec![ConfigurationReachability::new(
            configuration("acacia-runtime", "runtime-contract", "default"),
            true,
        )],
        vec![EvidenceRegistration::new(definition, Some(requirement_id))],
        Vec::new(),
    );

    let report = CompletenessRatchet::diagnose(&catalog(vec![requirement]), &inventory);
    assert!(report.is_complete(), "{:?}", report.findings());
}

#[test]
fn completeness_inventory_json_is_validated_and_canonical() {
    let requirement = requirement(
        "runtime.inventory.encoding",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::StateTransition,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let definition = definition(&requirement);
    let first = package("acacia-first");
    let second = package("acacia-second");
    let inventory = CompletenessInventory::new(
        vec![second.clone(), first.clone()],
        vec![
            CoverageMapping::new(second, vec![definition.clone()]),
            CoverageMapping::new(first, vec![definition.clone()]),
        ],
        Vec::new(),
        vec![EvidenceRegistration::new(definition, Some(requirement.id))],
        Vec::new(),
    );
    let encoded = inventory.encode_json().unwrap();

    let parsed = CompletenessInventory::parse_json(&encoded).unwrap();
    assert_eq!(parsed.encode_json().unwrap(), encoded);
    assert_eq!(parsed.workspace_subjects()[0].package(), "acacia-first");
    let noncanonical = encoded.replacen(',', ", ", 1);
    assert!(matches!(
        CompletenessInventory::parse_json(&noncanonical),
        Err(CompletenessInventoryParseError::Noncanonical)
    ));

    let mut invalid = inventory;
    invalid.workspace_subjects[0] = WorkspaceSubject::Crate {
        package: "plausible package".to_owned(),
    };
    let invalid = serde_json::to_string(&invalid).unwrap();
    assert!(matches!(
        CompletenessInventory::parse_json(&invalid),
        Err(CompletenessInventoryParseError::Input(_))
    ));
}

#[test]
fn same_named_targets_with_different_kinds_and_classes_do_not_alias() {
    let integration =
        WorkspaceSubject::target("acacia-runtime", "contract", "test", "integration-test").unwrap();
    let binary = WorkspaceSubject::target("acacia-runtime", "contract", "bin", "binary").unwrap();
    assert_ne!(integration, binary);
    assert_eq!(integration.target_kind(), Some("test"));
    assert_eq!(integration.target_class(), Some("integration-test"));

    let requirement = requirement(
        "runtime.target.identity",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::StructuralInspection,
            OracleIndependence::ImplementationCoupled,
            VerificationBoundary::ImplementationInternal,
        ),
    );
    let definition = definition(&requirement);
    let inventory = CompletenessInventory::new(
        vec![integration.clone(), binary.clone()],
        vec![CoverageMapping::new(integration, vec![definition.clone()])],
        Vec::new(),
        vec![EvidenceRegistration::new(
            definition,
            Some(requirement.id.clone()),
        )],
        Vec::new(),
    );
    let report = CompletenessRatchet::diagnose(&catalog(vec![requirement]), &inventory);
    assert!(report
        .findings()
        .contains(&CompletenessFinding::UnmappedWorkspaceSubject { subject: binary }));
}

#[test]
fn every_required_gap_has_a_distinct_typed_diagnostic() {
    let boundaryless = requirement(
        "runtime.boundary.missing",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::Scenario,
            OracleIndependence::ImplementationCoupled,
            VerificationBoundary::ImplementationInternal,
        ),
    );
    let critical = requirement(
        "runtime.oracle.coupled",
        RequirementCriticality::Critical,
        oracle(
            "primary",
            OracleClass::ReferenceModel,
            OracleIndependence::ImplementationCoupled,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let snapshot = requirement(
        "runtime.snapshot.only",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::RegressionSnapshot,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let covered = requirement(
        "runtime.covered.behavior",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::StateTransition,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let covered_definition = definition(&covered);
    let mapped = package("mapped-crate");
    let excluded_but_mapped = package("mapped-with-bad-exclusion");
    let orphan = evidence_id("orphan.runtime");
    let inventory = CompletenessInventory::new(
        vec![
            package("unmapped-crate"),
            target("unmapped-crate", "unmapped-target"),
            mapped.clone(),
            excluded_but_mapped.clone(),
        ],
        vec![
            CoverageMapping::new(mapped, vec![orphan.clone()]),
            CoverageMapping::new(
                excluded_but_mapped.clone(),
                vec![covered_definition.clone()],
            ),
        ],
        vec![ConfigurationReachability::new(
            configuration("mapped-crate", "runtime", "required-feature"),
            false,
        )],
        vec![
            EvidenceRegistration::new(orphan.clone(), None),
            EvidenceRegistration::new(covered_definition, Some(covered.id.clone())),
        ],
        vec![CompletenessExclusion::new(excluded_but_mapped, " \t")],
    );
    let report = CompletenessRatchet::diagnose(
        &catalog(vec![
            boundaryless.clone(),
            critical.clone(),
            snapshot.clone(),
            covered,
        ]),
        &inventory,
    );

    assert_eq!(
        report.count(CompletenessFindingKind::UnmappedWorkspaceSubject),
        2
    );
    for kind in [
        CompletenessFindingKind::UnreachableConfiguration,
        CompletenessFindingKind::EvidenceWithoutRequirement,
        CompletenessFindingKind::AcceptedRequirementWithoutBoundary,
        CompletenessFindingKind::CriticalClaimWithoutIndependentOracle,
        CompletenessFindingKind::SnapshotOnlySemanticClaim,
        CompletenessFindingKind::ExclusionWithoutRationale,
    ] {
        assert_eq!(report.count(kind), 1, "missing diagnostic {kind:?}");
    }
    assert!(report
        .findings()
        .contains(&CompletenessFinding::AcceptedRequirementWithoutBoundary {
            requirement_id: boundaryless.id,
        }));
    assert!(report.findings().contains(
        &CompletenessFinding::CriticalClaimWithoutIndependentOracle {
            requirement_id: critical.id,
        }
    ));
    assert!(report
        .findings()
        .contains(&CompletenessFinding::SnapshotOnlySemanticClaim {
            requirement_id: snapshot.id,
        }));
}

#[test]
fn only_a_nonblank_exclusion_can_exempt_unmapped_workspace_coverage() {
    let blank = package("blank-exclusion");
    let explained = package("explained-exclusion");
    let unreachable = configuration("explained-exclusion", "platform", "android");
    let inventory = CompletenessInventory::new(
        vec![blank.clone(), explained.clone()],
        Vec::new(),
        vec![ConfigurationReachability::new(unreachable.clone(), false)],
        Vec::new(),
        vec![
            CompletenessExclusion::new(blank.clone(), "\n"),
            CompletenessExclusion::new(explained, "Android SDK is not installed on the host gate"),
            CompletenessExclusion::new(
                unreachable.clone(),
                "Android SDK is not installed on the host gate",
            ),
        ],
    );
    let report = CompletenessRatchet::diagnose(&catalog(Vec::new()), &inventory);

    assert!(report
        .findings()
        .contains(&CompletenessFinding::UnmappedWorkspaceSubject {
            subject: blank.clone()
        }));
    assert!(report
        .findings()
        .contains(&CompletenessFinding::ExclusionWithoutRationale {
            subject: blank.into(),
        }));
    assert!(report
        .findings()
        .contains(&CompletenessFinding::UnreachableConfiguration {
            configuration: unreachable,
        }));
    assert_eq!(
        report.count(CompletenessFindingKind::UnmappedWorkspaceSubject),
        1
    );
}

#[test]
fn evidence_must_bind_to_its_exact_catalog_requirement() {
    let first = requirement(
        "runtime.first.behavior",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::Scenario,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let second = requirement(
        "runtime.second.behavior",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::Scenario,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let missing_registration = evidence_id("missing.registration");
    let mapped = package("acacia-runtime");
    let inventory = CompletenessInventory::new(
        vec![mapped.clone()],
        vec![CoverageMapping::new(
            mapped,
            vec![missing_registration.clone()],
        )],
        Vec::new(),
        vec![
            EvidenceRegistration::new(definition(&first), None),
            EvidenceRegistration::new(definition(&second), Some(first.id.clone())),
            EvidenceRegistration::new(evidence_id("unknown.definition"), Some(second.id.clone())),
        ],
        Vec::new(),
    );
    let report = CompletenessRatchet::diagnose(&catalog(vec![first, second]), &inventory);

    assert_eq!(
        report.count(CompletenessFindingKind::EvidenceWithoutRequirement),
        4
    );
    assert!(report
        .findings()
        .contains(&CompletenessFinding::EvidenceWithoutRequirement {
            evidence_id: missing_registration,
            declared_requirement: None,
        }));
}

#[test]
fn a_neighboring_registration_cannot_hide_missing_catalog_evidence() {
    let first = requirement(
        "runtime.first.registration",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::StateTransition,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let second = requirement(
        "runtime.second.registration",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::StateTransition,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let registered = definition(&first);
    let missing = definition(&second);
    let subject = package("runtime-registration");
    let inventory = CompletenessInventory::new(
        vec![subject.clone()],
        vec![CoverageMapping::new(subject, vec![registered.clone()])],
        Vec::new(),
        vec![EvidenceRegistration::new(
            registered,
            Some(first.id.clone()),
        )],
        Vec::new(),
    );

    let report = CompletenessRatchet::diagnose(&catalog(vec![first, second.clone()]), &inventory);

    assert!(report
        .findings()
        .contains(&CompletenessFinding::CatalogEvidenceUnregistered {
            evidence_id: missing,
            requirement_id: second.id,
        }));
    assert!(!report.is_complete());
}

#[test]
fn an_invalid_catalog_cannot_produce_a_complete_ratchet_report() {
    let report =
        CompletenessRatchet::diagnose(&catalog(Vec::new()), &CompletenessInventory::default());

    assert!(report
        .findings()
        .contains(&CompletenessFinding::InvalidCatalog));
    assert!(!report.is_complete());
}

#[test]
fn disputed_claims_do_not_impersonate_accepted_semantic_requirements() {
    let mut disputed = requirement(
        "runtime.disputed.snapshot",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::RegressionSnapshot,
            OracleIndependence::ImplementationCoupled,
            VerificationBoundary::ImplementationInternal,
        ),
    );
    disputed.sources = vec![source(SourceDisposition::Disputed)];
    let definition = definition(&disputed);
    let subject = package("acacia-runtime");
    let inventory = CompletenessInventory::new(
        vec![subject.clone()],
        vec![CoverageMapping::new(subject, vec![definition.clone()])],
        Vec::new(),
        vec![EvidenceRegistration::new(
            definition,
            Some(disputed.id.clone()),
        )],
        Vec::new(),
    );
    let report = CompletenessRatchet::diagnose(&catalog(vec![disputed]), &inventory);

    assert_eq!(
        report.count(CompletenessFindingKind::AcceptedRequirementWithoutBoundary),
        0
    );
    assert_eq!(
        report.count(CompletenessFindingKind::SnapshotOnlySemanticClaim),
        0
    );
}

#[test]
fn a_behavioral_oracle_prevents_snapshot_only_classification() {
    let mut requirement = requirement(
        "runtime.semantic.projection",
        RequirementCriticality::Required,
        oracle(
            "snapshot",
            OracleClass::RegressionSnapshot,
            OracleIndependence::ImplementationCoupled,
            VerificationBoundary::PublicBehavior,
        ),
    );
    requirement.oracles.push(oracle(
        "semantic",
        OracleClass::StateTransition,
        OracleIndependence::IndependentlyDerived,
        VerificationBoundary::PublicBehavior,
    ));
    let report = CompletenessRatchet::diagnose(
        &catalog(vec![requirement]),
        &CompletenessInventory::default(),
    );

    assert_eq!(
        report.count(CompletenessFindingKind::SnapshotOnlySemanticClaim),
        0
    );
}

#[test]
fn duplicate_discovery_facts_cannot_inflate_diagnostic_counts() {
    let subject = package("unmapped");
    let configuration =
        ConfigurationReachability::new(configuration("unmapped", "target", "feature"), false);
    let exclusion = CompletenessExclusion::new(subject.clone(), "");
    let inventory = CompletenessInventory::new(
        vec![subject.clone(), subject],
        Vec::new(),
        vec![configuration.clone(), configuration],
        Vec::new(),
        vec![exclusion.clone(), exclusion],
    );
    let first = CompletenessRatchet::diagnose(&catalog(Vec::new()), &inventory);
    let second = CompletenessRatchet::diagnose(&catalog(Vec::new()), &inventory);

    assert_eq!(first, second);
    assert_eq!(first.findings().len(), 4);
    assert_eq!(first.count(CompletenessFindingKind::InvalidCatalog), 1);
    assert_eq!(
        first.count(CompletenessFindingKind::UnmappedWorkspaceSubject),
        1
    );
    assert_eq!(
        first.count(CompletenessFindingKind::UnreachableConfiguration),
        1
    );
    assert_eq!(
        first.count(CompletenessFindingKind::ExclusionWithoutRationale),
        1
    );
}

#[test]
fn inventory_identifiers_reject_whitespace_and_control_characters() {
    for invalid in [
        "",
        " ",
        " acacia",
        "acacia ",
        "acacia runtime",
        "acacia\nruntime",
    ] {
        assert!(WorkspaceSubject::crate_package(invalid).is_err());
    }
    let error = ConfigurationIdentity::new("acacia", "runtime", "\t")
        .expect_err("configuration identity must be canonical");
    assert_eq!(error.field(), "configuration");
}
