use super::*;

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
    let catalog = catalog(vec![requirement.clone()]);
    let first = package("acacia-first");
    let second = package("acacia-second");
    let inventory = CompletenessInventory::new(
        catalog_digest(&catalog),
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
    assert_eq!(parsed.catalog_digest(), &catalog_digest(&catalog));
    assert_eq!(parsed.workspace_subjects()[0].package(), "acacia-first");
    let mut rebound = parsed.clone();
    rebound.catalog_digest = EvidenceDigest::from_bytes(b"different-catalog");
    assert_ne!(rebound.encode_json().unwrap(), encoded);
    assert_ne!(rebound.digest().unwrap(), parsed.digest().unwrap());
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
fn a_stale_inventory_catalog_binding_cannot_produce_a_complete_report() {
    let requirement = requirement(
        "runtime.catalog.binding",
        RequirementCriticality::Required,
        oracle(
            "primary",
            OracleClass::StateTransition,
            OracleIndependence::IndependentlyDerived,
            VerificationBoundary::PublicBehavior,
        ),
    );
    let catalog = catalog(vec![requirement]);
    let actual_catalog_digest = catalog_digest(&catalog);
    let inventory_catalog_digest = EvidenceDigest::from_bytes(b"stale-catalog");
    let mut inventory = empty_inventory(&catalog);
    inventory.catalog_digest = inventory_catalog_digest.clone();

    let report = CompletenessRatchet::diagnose(&catalog, &inventory);

    assert!(!report.is_complete());
    assert!(
        report
            .findings()
            .contains(&CompletenessFinding::CatalogDigestMismatch {
                inventory_catalog_digest,
                actual_catalog_digest,
            })
    );
}
