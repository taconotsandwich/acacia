use acacia_validation::{
    CompletenessFindingKind, CompletenessInventory, CompletenessRatchet,
    ConfigurationReachability,
};

#[test]
fn live_formal_report_is_deterministic_and_complete_for_reviewed_release_scope() {
    let catalog = formal::live_catalog().unwrap();
    let first = formal::live_completeness_inventory().unwrap();
    let second = formal::live_completeness_inventory().unwrap();
    assert_eq!(first.encode_json().unwrap(), second.encode_json().unwrap());
    assert_eq!(
        first.digest().unwrap().as_str(),
        second.digest().unwrap().as_str()
    );

    let report = CompletenessRatchet::diagnose(&catalog, &first);
    assert!(catalog.completeness.is_complete());
    assert!(report.is_complete(), "{:?}", report.findings());
    assert!(report.findings().is_empty());
    assert!(first
        .configurations()
        .iter()
        .all(ConfigurationReachability::is_reachable));
    let acceptance = catalog
        .requirements
        .iter()
        .find(|requirement| requirement.id.as_str() == "testing.verifier.acceptance")
        .expect("release catalog retains its acceptance verifier requirement");
    let feature_source = acceptance
        .sources
        .iter()
        .find(|source| source.document == "crates/acacia-acceptance/tests/features")
        .expect("acceptance requirement binds the reviewed feature inventory");
    assert!(feature_source.revision.starts_with("sha256:"));
    assert!(feature_source.locator.contains("approved definitions=57"));
    assert!(feature_source.locator.contains("expanded executions=85"));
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
fn live_formal_report_rejects_a_removed_exclusion_or_reachability_lease() {
    let catalog = formal::live_catalog().unwrap();
    let inventory = formal::live_completeness_inventory().unwrap();
    let without_exclusion = CompletenessInventory::new(
        inventory.catalog_digest().clone(),
        inventory.workspace_subjects().to_vec(),
        inventory.coverage().to_vec(),
        inventory.configurations().to_vec(),
        inventory.evidence().to_vec(),
        inventory.exclusions()[1..].to_vec(),
    );
    assert_eq!(
        CompletenessRatchet::diagnose(&catalog, &without_exclusion)
            .count(CompletenessFindingKind::UnmappedWorkspaceSubject),
        1
    );

    let mut configurations = inventory.configurations().to_vec();
    configurations[0] =
        ConfigurationReachability::new(configurations[0].identity().clone(), false);
    let unreachable = CompletenessInventory::new(
        inventory.catalog_digest().clone(),
        inventory.workspace_subjects().to_vec(),
        inventory.coverage().to_vec(),
        configurations,
        inventory.evidence().to_vec(),
        inventory.exclusions().to_vec(),
    );
    assert_eq!(
        CompletenessRatchet::diagnose(&catalog, &unreachable)
            .count(CompletenessFindingKind::UnreachableConfiguration),
        1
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
