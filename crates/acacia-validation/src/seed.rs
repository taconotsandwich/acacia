use crate::{
    CatalogCompleteness, EvidenceDefinitionId, MutationId, NegativeControl, NegativeControlId,
    Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength, RequiredEvidence,
    Requirement, RequirementCriticality, RequirementId, SourceAuthority, SourceDisposition,
    SourceProvenance, SourceUse, ValidationCatalog, VerificationBoundary,
};

pub fn representative_catalog(spec_revision: impl Into<String>) -> ValidationCatalog {
    let spec_revision = spec_revision.into();
    ValidationCatalog {
        scope: "representative formal-validation requirements".to_owned(),
        completeness: CatalogCompleteness::Partial {
            rationale: "The design notes are outdated and uncommitted; candidate claims must be reconciled with current code before the catalog can claim complete coverage.".to_owned(),
            omitted_scopes: vec![
                "remaining design phase-gate claims".to_owned(),
                "workspace test-target and feature-matrix inventory".to_owned(),
                "platform, GPU, FFI, and manual validation boundaries".to_owned(),
            ],
        },
        requirements: vec![
            pipeline_order_requirement(&spec_revision),
            target_artifact_format_requirement(&spec_revision),
            verification_boundary_requirement(&spec_revision),
        ],
    }
}

fn pipeline_order_requirement(spec_revision: &str) -> Requirement {
    Requirement {
        id: requirement_id("build.pipeline.stages-ordered"),
        statement: "Every build stage begins only after its declared predecessor completes."
            .to_owned(),
        criticality: RequirementCriticality::Critical,
        sources: vec![candidate_spec_source(
            spec_revision,
            "6d_build-system.md",
            "Phase Gate: Build System / Pipeline stage ordering",
        )],
        oracles: vec![
            Oracle {
                id: oracle_id("structured-stage-trace"),
                class: OracleClass::Scenario,
                independence: OracleIndependence::ImplementationCoupled,
                strength: OracleStrength::Behavioral,
                boundary: VerificationBoundary::ImplementationInternal,
                description: "Observe stage start and completion events from an instrumented fixture build."
                    .to_owned(),
            },
            Oracle {
                id: oracle_id("declared-order-model"),
                class: OracleClass::ReferenceModel,
                independence: OracleIndependence::IndependentlyDerived,
                strength: OracleStrength::Independent,
                boundary: VerificationBoundary::IndependentReference,
                description: "Compare the observed trace with a separately encoded stage partial-order model."
                    .to_owned(),
            },
        ],
        evidence: vec![required_evidence(
            "build.pipeline.stage-order",
            "declared-order-model",
            "headless",
        )],
        negative_controls: vec![NegativeControl {
            id: negative_control_id("swap-adjacent-stages"),
            oracle_id: oracle_id("declared-order-model"),
            mutation_id: mutation_id("pipeline.swap-adjacent-stages"),
            mutation: "Swap two dependent adjacent stages in the observed trace.".to_owned(),
            expected_detection: "The reference model rejects the reordered trace.".to_owned(),
        }],
    }
}

fn target_artifact_format_requirement(spec_revision: &str) -> Requirement {
    Requirement {
        id: requirement_id("build.artifact.matches-target-format"),
        statement: "A produced target artifact has the binary format and architecture declared by its target triple."
            .to_owned(),
        criticality: RequirementCriticality::Critical,
        sources: vec![candidate_spec_source(
            spec_revision,
            "6d_build-system.md",
            "Phase Gate: Build System / Cross-compilation target correctness",
        )],
        oracles: vec![Oracle {
            id: oracle_id("independent-object-parser"),
            class: OracleClass::ExternalConformance,
            independence: OracleIndependence::ExternalAuthority,
            strength: OracleStrength::Independent,
            boundary: VerificationBoundary::ExternalAuthority,
            description:
                "Inspect the artifact with an independently maintained object-format parser."
                    .to_owned(),
        }],
        evidence: vec![required_evidence(
            "build.artifact.target-format",
            "independent-object-parser",
            "host-toolchain",
        )],
        negative_controls: vec![NegativeControl {
            id: negative_control_id("mismatched-format-fixture"),
            oracle_id: oracle_id("independent-object-parser"),
            mutation_id: mutation_id("artifact.mismatched-format-fixture"),
            mutation: "Present a valid artifact for a different architecture or object format.".to_owned(),
            expected_detection: "The parser reports a target-format or architecture mismatch.".to_owned(),
        }],
    }
}

fn verification_boundary_requirement(spec_revision: &str) -> Requirement {
    Requirement {
        id: requirement_id("testing.phase-gate.boundary-explicit"),
        statement:
            "Each qualified phase gate identifies behavior outside deterministic automation."
                .to_owned(),
        criticality: RequirementCriticality::Required,
        sources: vec![candidate_spec_source(
            spec_revision,
            "the design notes",
            "Phase Gate Format / Verification Boundary",
        )],
        oracles: vec![Oracle {
            id: oracle_id("phase-gate-structure-inspection"),
            class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            strength: OracleStrength::Behavioral,
            boundary: VerificationBoundary::PublicBehavior,
            description:
                "Parse each accepted phase gate and require an explicit verification-boundary section."
                    .to_owned(),
        }],
        evidence: vec![required_evidence(
            "testing.phase-gate.boundary",
            "phase-gate-structure-inspection",
            "headless",
        )],
        negative_controls: Vec::new(),
    }
}

fn candidate_spec_source(spec_revision: &str, document: &str, locator: &str) -> SourceProvenance {
    SourceProvenance {
        origin: "design-notes".to_owned(),
        revision: spec_revision.to_owned(),
        document: document.to_owned(),
        locator: locator.to_owned(),
        authority: SourceAuthority::UntrustedCandidate,
        source_use: SourceUse::Contextual,
        disposition: SourceDisposition::Disputed,
    }
}

fn required_evidence(id: &str, oracle_id: &str, environment: &str) -> RequiredEvidence {
    RequiredEvidence {
        id: EvidenceDefinitionId::parse(id).expect("seeded evidence ids are valid"),
        oracle_id: self::oracle_id(oracle_id),
        environment: environment.to_owned(),
        required: true,
    }
}

fn requirement_id(value: &str) -> RequirementId {
    RequirementId::parse(value).expect("seeded requirement ids are valid")
}

fn oracle_id(value: &str) -> OracleId {
    OracleId::parse(value).expect("seeded oracle ids are valid")
}

fn negative_control_id(value: &str) -> NegativeControlId {
    NegativeControlId::parse(value).expect("seeded negative-control ids are valid")
}

fn mutation_id(value: &str) -> MutationId {
    MutationId::parse(value).expect("seeded mutation ids are valid")
}
