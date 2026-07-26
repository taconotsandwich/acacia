use crate::{
    CatalogCompleteness, NegativeControl, Oracle, OracleClass, OracleIndependence, Requirement,
    RequirementCriticality, RequirementId, SourceAuthority, SourceProvenance, SourceUse,
    ValidationCatalog,
};

const SPEC_REVISION: &str = "ed1216a3a9865626cec33f6ef5888456c6ec005e+dirty";

pub fn representative_catalog() -> ValidationCatalog {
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
            pipeline_order_requirement(),
            target_artifact_format_requirement(),
            verification_boundary_requirement(),
        ],
    }
}

fn pipeline_order_requirement() -> Requirement {
    Requirement {
        id: requirement_id("build.pipeline.stages-ordered"),
        statement: "Every build stage begins only after its declared predecessor completes."
            .to_owned(),
        criticality: RequirementCriticality::Critical,
        sources: vec![candidate_spec_source(
            "6d_build-system.md",
            "Phase Gate: Build System / Pipeline stage ordering",
        )],
        oracles: vec![
            Oracle {
                id: "structured-stage-trace".to_owned(),
                class: OracleClass::Scenario,
                independence: OracleIndependence::ImplementationCoupled,
                description: "Observe stage start and completion events from an instrumented fixture build."
                    .to_owned(),
            },
            Oracle {
                id: "declared-order-model".to_owned(),
                class: OracleClass::ReferenceModel,
                independence: OracleIndependence::IndependentlyDerived,
                description: "Compare the observed trace with a separately encoded stage partial-order model."
                    .to_owned(),
            },
        ],
        negative_control: Some(NegativeControl {
            id: "swap-adjacent-stages".to_owned(),
            mutation: "Swap two dependent adjacent stages in the observed trace.".to_owned(),
            expected_detection: "The reference model rejects the reordered trace.".to_owned(),
        }),
    }
}

fn target_artifact_format_requirement() -> Requirement {
    Requirement {
        id: requirement_id("build.artifact.matches-target-format"),
        statement: "A produced target artifact has the binary format and architecture declared by its target triple."
            .to_owned(),
        criticality: RequirementCriticality::Critical,
        sources: vec![candidate_spec_source(
            "6d_build-system.md",
            "Phase Gate: Build System / Cross-compilation target correctness",
        )],
        oracles: vec![Oracle {
            id: "independent-object-parser".to_owned(),
            class: OracleClass::ExternalConformance,
            independence: OracleIndependence::ExternalAuthority,
            description:
                "Inspect the artifact with an independently maintained object-format parser."
                    .to_owned(),
        }],
        negative_control: Some(NegativeControl {
            id: "mismatched-format-fixture".to_owned(),
            mutation: "Present a valid artifact for a different architecture or object format.".to_owned(),
            expected_detection: "The parser reports a target-format or architecture mismatch.".to_owned(),
        }),
    }
}

fn verification_boundary_requirement() -> Requirement {
    Requirement {
        id: requirement_id("testing.phase-gate.boundary-explicit"),
        statement:
            "Each qualified phase gate identifies behavior outside deterministic automation."
                .to_owned(),
        criticality: RequirementCriticality::Required,
        sources: vec![candidate_spec_source(
            "the design notes",
            "Phase Gate Format / Verification Boundary",
        )],
        oracles: vec![Oracle {
            id: "phase-gate-structure-inspection".to_owned(),
            class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            description:
                "Parse each accepted phase gate and require an explicit verification-boundary section."
                    .to_owned(),
        }],
        negative_control: None,
    }
}

fn candidate_spec_source(document: &str, locator: &str) -> SourceProvenance {
    SourceProvenance {
        origin: "design-notes".to_owned(),
        revision: SPEC_REVISION.to_owned(),
        document: document.to_owned(),
        locator: locator.to_owned(),
        authority: SourceAuthority::UntrustedCandidate,
        source_use: SourceUse::Normative,
    }
}

fn requirement_id(value: &str) -> RequirementId {
    RequirementId::parse(value).expect("seeded requirement ids are valid")
}
