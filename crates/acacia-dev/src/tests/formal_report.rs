use acacia_validation::{
    CompletenessFinding, CompletenessFindingKind, CompletenessInventory, CompletenessRatchet,
    ConfigurationIdentity,
};

#[test]
fn live_formal_report_is_deterministic_and_honestly_incomplete() {
    let catalog = formal::live_catalog().unwrap();
    let first = formal::live_completeness_inventory().unwrap();
    let second = formal::live_completeness_inventory().unwrap();
    assert_eq!(first.encode_json().unwrap(), second.encode_json().unwrap());
    assert_eq!(
        first.digest().unwrap().as_str(),
        second.digest().unwrap().as_str()
    );

    let report = CompletenessRatchet::diagnose(&catalog, &first);
    assert!(!report.is_complete());
    assert_eq!(
        report.count(CompletenessFindingKind::CatalogDeclaresPartialCoverage),
        1
    );
    assert!(
        report.count(CompletenessFindingKind::UnmappedWorkspaceSubject)
            + report.count(CompletenessFindingKind::UnreachableConfiguration)
            > 0,
        "the diagnostic phase must expose a real workspace or configuration gap"
    );
    assert!(report
        .findings()
        .contains(&CompletenessFinding::UnreachableConfiguration {
            configuration: ConfigurationIdentity::new(
                "acacia-net",
                "benchmark:bench:replication_sparse",
                "required=replication",
            )
            .unwrap(),
        }));
}

#[test]
fn live_formal_report_detects_the_omission_of_a_real_coverage_mapping() {
    let catalog = formal::live_catalog().unwrap();
    let inventory = formal::live_completeness_inventory().unwrap();
    assert!(
        !inventory.coverage().is_empty(),
        "live inventory must map at least one Cargo subject before omission testing"
    );
    let omitted = CompletenessInventory::new(
        inventory.catalog_digest().clone(),
        inventory.workspace_subjects().to_vec(),
        inventory.coverage()[1..].to_vec(),
        inventory.configurations().to_vec(),
        inventory.evidence().to_vec(),
        inventory.exclusions().to_vec(),
    );
    let baseline = CompletenessRatchet::diagnose(&catalog, &inventory);
    let attacked = CompletenessRatchet::diagnose(&catalog, &omitted);
    assert_eq!(
        attacked.count(CompletenessFindingKind::UnmappedWorkspaceSubject),
        baseline.count(CompletenessFindingKind::UnmappedWorkspaceSubject) + 1
    );
    assert_ne!(
        inventory.digest().unwrap().as_str(),
        omitted.digest().unwrap().as_str()
    );
}

#[test]
fn live_formal_inventory_registers_only_bound_projected_evidence() {
    let projection = formal::live_projection().unwrap();
    let inventory = formal::live_completeness_inventory().unwrap();
    let registered = inventory
        .evidence()
        .iter()
        .map(|registration| registration.id().clone())
        .collect::<std::collections::BTreeSet<_>>();
    let bound = projection
        .verifier_steps()
        .iter()
        .flat_map(|step| step.evidence_ids.iter().cloned())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(registered, bound);
    assert_eq!(registered.len(), inventory.evidence().len());
    assert!(inventory
        .evidence()
        .iter()
        .all(|registration| registration.requirement_id().is_some()));
}
