use super::*;
use crate::{
    MutationId, NegativeControl, NegativeControlId, Oracle, OracleClass, OracleId,
    OracleIndependence, OracleStrength, RequiredEvidence, RequirementCriticality, SourceAuthority,
    SourceDisposition, SourceProvenance, SourceUse, VerificationBoundary,
};

fn shard_id(value: &str) -> DomainShardId {
    DomainShardId::parse(value).unwrap()
}

fn scenario_id(value: &str) -> GherkinScenarioId {
    GherkinScenarioId::parse(value).unwrap()
}

fn requirement_id(value: &str) -> RequirementId {
    RequirementId::parse(value).unwrap()
}

fn evidence_id(value: &str) -> EvidenceDefinitionId {
    EvidenceDefinitionId::parse(value).unwrap()
}

fn oracle_id(value: &str) -> OracleId {
    OracleId::parse(value).unwrap()
}

fn control_id(value: &str) -> NegativeControlId {
    NegativeControlId::parse(value).unwrap()
}

fn mutation_id(value: &str) -> MutationId {
    MutationId::parse(value).unwrap()
}

fn source(document: &str) -> SourceProvenance {
    SourceProvenance {
        origin: "acacia repository".to_owned(),
        revision: "0123456789abcdef".to_owned(),
        document: document.to_owned(),
        locator: "requirement".to_owned(),
        authority: SourceAuthority::RepositoryContract,
        source_use: SourceUse::Normative,
        disposition: SourceDisposition::Accepted,
    }
}

fn requirement(id: &str, evidence: &str, document: &str) -> Requirement {
    Requirement {
        id: requirement_id(id),
        statement: format!("{id} must hold"),
        criticality: RequirementCriticality::Required,
        sources: vec![source(document)],
        oracles: vec![Oracle {
            id: oracle_id("behavior"),
            class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            strength: OracleStrength::Independent,
            boundary: VerificationBoundary::PublicBehavior,
            description: "observe the public state transition".to_owned(),
        }],
        evidence: vec![RequiredEvidence {
            id: evidence_id(evidence),
            oracle_id: oracle_id("behavior"),
            environment: "host".to_owned(),
            required: true,
        }],
        negative_controls: Vec::new(),
    }
}

fn binding(scenario: &str, requirement: &str, evidence: &str) -> GherkinScenarioBinding {
    GherkinScenarioBinding::new(
        scenario_id(scenario),
        requirement_id(requirement),
        evidence_id(evidence),
    )
}

fn shard(
    id: &str,
    requirement: Requirement,
    scenario: GherkinScenarioBinding,
) -> ValidationDomainShard {
    ValidationDomainShard::new(shard_id(id), vec![requirement], vec![scenario]).unwrap()
}

fn partial() -> CatalogCompleteness {
    CatalogCompleteness::Partial {
        rationale: "fixture covers only the selected domain shards".to_owned(),
        omitted_scopes: vec!["other domains".to_owned()],
    }
}

#[test]
fn stable_shard_and_scenario_ids_reject_ambiguous_forms() {
    for invalid in [
        "",
        "runtime",
        ".runtime",
        "runtime.",
        "Runtime.play",
        "runtime..play",
        "runtime_play.core",
    ] {
        assert!(
            DomainShardId::parse(invalid).is_err(),
            "{invalid:?} must not identify a shard"
        );
    }
    for invalid in [
        "",
        "runtime-001",
        "Runtime-play-001",
        "runtime_play_smoke_001",
        "runtime-play-smoke",
        "runtime-play-smoke-01",
        "runtime--smoke-001",
    ] {
        assert!(
            GherkinScenarioId::parse(invalid).is_err(),
            "{invalid:?} must not identify a scenario"
        );
    }
    assert_eq!(shard_id("runtime.play-mode").as_str(), "runtime.play-mode");
    assert_eq!(
        scenario_id("runtime-play-smoke-001").as_str(),
        "runtime-play-smoke-001"
    );
}

#[test]
fn shard_encoding_is_canonical_ordered_and_round_trips_exactly() {
    let second = requirement(
        "runtime.play.second",
        "gherkin.runtime.second",
        "runtime-second.feature",
    );
    let first = requirement(
        "runtime.play.first",
        "gherkin.runtime.first",
        "runtime-first.feature",
    );
    let shard = ValidationDomainShard::new(
        shard_id("runtime.play"),
        vec![second, first],
        vec![
            binding(
                "runtime-play-second-002",
                "runtime.play.second",
                "gherkin.runtime.second",
            ),
            binding(
                "runtime-play-first-001",
                "runtime.play.first",
                "gherkin.runtime.first",
            ),
        ],
    )
    .unwrap();

    let canonical = shard.canonical_bytes().unwrap();
    let parsed = ValidationDomainShard::parse_canonical(&canonical).unwrap();
    assert_eq!(parsed.canonical_bytes().unwrap(), canonical);
    let text = std::str::from_utf8(&canonical).unwrap();
    assert!(text.find("runtime.play.first").unwrap() < text.find("runtime.play.second").unwrap());
    assert!(
        text.find("runtime-play-first-001").unwrap()
            < text.find("runtime-play-second-002").unwrap()
    );

    let pretty = serde_json::to_vec_pretty(&parsed).unwrap();
    assert_eq!(
        ValidationDomainShard::parse_canonical(&pretty).unwrap_err(),
        DomainShardParseError::NonCanonical
    );
    let unknown = text.replacen("{\"shard_id\":", "{\"unexpected\":true,\"shard_id\":", 1);
    assert!(matches!(
        ValidationDomainShard::parse_canonical(unknown.as_bytes()),
        Err(DomainShardParseError::Json(_))
    ));
}

#[test]
fn disjoint_shards_merge_into_the_existing_catalog_model() {
    let runtime = shard(
        "runtime.play",
        requirement(
            "runtime.play.snapshot",
            "gherkin.runtime.snapshot",
            "runtime.feature",
        ),
        binding(
            "runtime-play-snapshot-001",
            "runtime.play.snapshot",
            "gherkin.runtime.snapshot",
        ),
    );
    let editor = shard(
        "editor.project",
        requirement(
            "editor.project.reopen",
            "gherkin.editor.reopen",
            "editor.feature",
        ),
        binding(
            "editor-project-reopen-001",
            "editor.project.reopen",
            "gherkin.editor.reopen",
        ),
    );

    let catalog =
        merge_domain_shards("formal validation", partial(), vec![runtime, editor]).unwrap();
    catalog.validate().unwrap();
    assert_eq!(catalog.requirements.len(), 2);
    assert!(
        catalog
            .requirement(&requirement_id("runtime.play.snapshot"))
            .is_some()
    );
    assert!(
        catalog
            .requirement(&requirement_id("editor.project.reopen"))
            .is_some()
    );
    assert_eq!(catalog.canonical_bytes().unwrap(), {
        let mut reversed = catalog.clone();
        reversed.requirements.reverse();
        reversed.canonical_bytes().unwrap()
    });
}

#[test]
fn duplicate_stable_identities_fail_closed_across_shards() {
    let first = shard(
        "runtime.first",
        requirement(
            "runtime.play.snapshot",
            "gherkin.runtime.snapshot",
            "first.feature",
        ),
        binding(
            "runtime-play-snapshot-001",
            "runtime.play.snapshot",
            "gherkin.runtime.snapshot",
        ),
    );
    let duplicate_shard = ValidationDomainShard::new(
        shard_id("runtime.first"),
        vec![requirement(
            "runtime.play.second",
            "gherkin.runtime.second",
            "second.feature",
        )],
        vec![binding(
            "runtime-play-second-002",
            "runtime.play.second",
            "gherkin.runtime.second",
        )],
    )
    .unwrap();
    assert!(matches!(
        merge_domain_shards(
            "duplicate shard",
            partial(),
            vec![first.clone(), duplicate_shard]
        ),
        Err(DomainShardMergeError::MergeIssues(issues))
            if issues.iter().any(|issue| matches!(
                issue,
                DomainShardMergeIssue::DuplicateShardId { .. }
            ))
    ));

    let duplicate_all = ValidationDomainShard::new(
        shard_id("runtime.second"),
        first.requirements().to_vec(),
        first.gherkin_scenarios().to_vec(),
    )
    .unwrap();
    let error = merge_domain_shards("duplicate bindings", partial(), vec![first, duplicate_all])
        .unwrap_err();
    let DomainShardMergeError::MergeIssues(issues) = error else {
        panic!("expected duplicate merge issues");
    };
    assert!(
        issues
            .iter()
            .any(|issue| matches!(issue, DomainShardMergeIssue::DuplicateRequirementId { .. }))
    );
    assert!(issues.iter().any(|issue| matches!(
        issue,
        DomainShardMergeIssue::DuplicateEvidenceDefinitionId { .. }
    )));
    assert!(
        issues
            .iter()
            .any(|issue| matches!(issue, DomainShardMergeIssue::DuplicateScenarioId { .. }))
    );
}

#[test]
fn unknown_requirement_or_evidence_bindings_are_rejected() {
    let requirement = requirement(
        "runtime.play.snapshot",
        "gherkin.runtime.snapshot",
        "runtime.feature",
    );
    let unknown_requirement = ValidationDomainShard::new(
        shard_id("runtime.unknown-requirement"),
        vec![requirement.clone()],
        vec![binding(
            "runtime-play-unknown-001",
            "runtime.play.unknown",
            "gherkin.runtime.snapshot",
        )],
    )
    .unwrap_err();
    assert!(
        unknown_requirement
            .issues()
            .contains(&DomainShardIssue::UnknownScenarioRequirement {
                scenario_id: scenario_id("runtime-play-unknown-001"),
                requirement_id: requirement_id("runtime.play.unknown"),
            })
    );

    let unknown_evidence = ValidationDomainShard::new(
        shard_id("runtime.unknown-evidence"),
        vec![requirement],
        vec![binding(
            "runtime-play-unknown-002",
            "runtime.play.snapshot",
            "gherkin.runtime.unknown",
        )],
    )
    .unwrap_err();
    assert!(
        unknown_evidence
            .issues()
            .contains(&DomainShardIssue::UnknownScenarioEvidence {
                scenario_id: scenario_id("runtime-play-unknown-002"),
                evidence_id: evidence_id("gherkin.runtime.unknown"),
            })
    );
}

#[test]
fn scenario_evidence_cannot_be_transplanted_between_requirements() {
    let first = requirement(
        "runtime.play.first",
        "gherkin.runtime.first",
        "first.feature",
    );
    let second = requirement(
        "runtime.play.second",
        "gherkin.runtime.second",
        "second.feature",
    );
    let error = ValidationDomainShard::new(
        shard_id("runtime.play"),
        vec![first, second],
        vec![binding(
            "runtime-play-first-001",
            "runtime.play.first",
            "gherkin.runtime.second",
        )],
    )
    .unwrap_err();

    assert!(
        error
            .issues()
            .contains(&DomainShardIssue::TransplantedScenarioEvidence {
                scenario_id: scenario_id("runtime-play-first-001"),
                evidence_id: evidence_id("gherkin.runtime.second"),
                declared_requirement: requirement_id("runtime.play.first"),
                owning_requirement: requirement_id("runtime.play.second"),
            })
    );

    let runtime_requirement = requirement(
        "runtime.play.local",
        "gherkin.runtime.local",
        "runtime.feature",
    );
    let editor_requirement = requirement(
        "editor.project.remote",
        "gherkin.editor.remote",
        "editor.feature",
    );
    let transplanted_shard = ValidationDomainShard {
        shard_id: shard_id("runtime.cross-shard"),
        requirements: vec![runtime_requirement],
        gherkin_scenarios: vec![binding(
            "runtime-play-cross-shard-002",
            "editor.project.remote",
            "gherkin.editor.remote",
        )],
    };
    let editor_shard = shard(
        "editor.project",
        editor_requirement,
        binding(
            "editor-project-remote-001",
            "editor.project.remote",
            "gherkin.editor.remote",
        ),
    );
    assert!(matches!(
        merge_domain_shards(
            "cross-shard transplant",
            partial(),
            vec![transplanted_shard, editor_shard],
        ),
        Err(DomainShardMergeError::InvalidShard { source, .. })
            if source.issues().contains(&DomainShardIssue::UnknownScenarioRequirement {
                scenario_id: scenario_id("runtime-play-cross-shard-002"),
                requirement_id: requirement_id("editor.project.remote"),
            })
    ));
}

#[test]
fn duplicate_evidence_within_one_requirement_is_rejected() {
    let mut requirement = requirement(
        "runtime.play.snapshot",
        "gherkin.runtime.snapshot",
        "runtime.feature",
    );
    requirement.evidence.push(requirement.evidence[0].clone());
    let error = ValidationDomainShard::new(
        shard_id("runtime.duplicate-evidence"),
        vec![requirement],
        vec![binding(
            "runtime-play-snapshot-001",
            "runtime.play.snapshot",
            "gherkin.runtime.snapshot",
        )],
    )
    .unwrap_err();

    assert!(
        error
            .issues()
            .contains(&DomainShardIssue::DuplicateEvidenceDefinitionId {
                evidence_id: evidence_id("gherkin.runtime.snapshot"),
            })
    );
}

#[test]
fn binding_field_mutations_cannot_preserve_a_valid_shard() {
    let base_requirement = requirement(
        "runtime.play.snapshot",
        "gherkin.runtime.snapshot",
        "runtime.feature",
    );
    let mutations = [
        binding(
            "runtime-play-mutated-001",
            "runtime.play.unknown",
            "gherkin.runtime.snapshot",
        ),
        binding(
            "runtime-play-mutated-002",
            "runtime.play.snapshot",
            "gherkin.runtime.unknown",
        ),
    ];
    for (index, mutation) in mutations.into_iter().enumerate() {
        assert!(
            ValidationDomainShard::new(
                shard_id(&format!("runtime.mutation-{index}")),
                vec![base_requirement.clone()],
                vec![mutation],
            )
            .is_err()
        );
    }
}

#[test]
fn malformed_nested_machine_ids_are_rejected_during_deserialization() {
    let shard = shard(
        "runtime.play",
        requirement(
            "runtime.play.snapshot",
            "gherkin.runtime.snapshot",
            "runtime.feature",
        ),
        binding(
            "runtime-play-snapshot-001",
            "runtime.play.snapshot",
            "gherkin.runtime.snapshot",
        ),
    );
    let canonical = String::from_utf8(shard.canonical_bytes().unwrap()).unwrap();
    let malformed_scenario =
        canonical.replace("runtime-play-snapshot-001", "Runtime_Play_Snapshot");
    assert!(matches!(
        ValidationDomainShard::parse_canonical(malformed_scenario.as_bytes()),
        Err(DomainShardParseError::Json(_))
    ));
    let malformed_shard = canonical.replace("runtime.play", "Runtime_Play");
    assert!(matches!(
        ValidationDomainShard::parse_canonical(malformed_shard.as_bytes()),
        Err(DomainShardParseError::Json(_))
    ));
}

#[test]
fn catalog_validation_remains_the_final_merge_authority() {
    let mut invalid = requirement(
        "runtime.play.snapshot",
        "gherkin.runtime.snapshot",
        "runtime.feature",
    );
    invalid.statement.clear();
    let shard = ValidationDomainShard::new(
        shard_id("runtime.play"),
        vec![invalid],
        vec![binding(
            "runtime-play-snapshot-001",
            "runtime.play.snapshot",
            "gherkin.runtime.snapshot",
        )],
    )
    .unwrap();

    assert!(matches!(
        merge_domain_shards("invalid catalog", partial(), vec![shard]),
        Err(DomainShardMergeError::Catalog(_))
    ));
}

#[test]
fn shard_model_does_not_invent_critical_negative_controls() {
    let mut critical = requirement(
        "runtime.play.critical",
        "gherkin.runtime.critical",
        "runtime.feature",
    );
    critical.criticality = RequirementCriticality::Critical;
    critical.negative_controls = vec![NegativeControl {
        id: control_id("known-bad"),
        oracle_id: oracle_id("behavior"),
        mutation_id: mutation_id("runtime.corrupt-transition"),
        mutation: "corrupt the state transition".to_owned(),
        expected_detection: "the independent oracle rejects it".to_owned(),
    }];
    let shard = ValidationDomainShard::new(
        shard_id("runtime.critical"),
        vec![critical],
        vec![binding(
            "runtime-play-critical-001",
            "runtime.play.critical",
            "gherkin.runtime.critical",
        )],
    )
    .unwrap();

    merge_domain_shards("critical catalog", partial(), vec![shard]).unwrap();
}
