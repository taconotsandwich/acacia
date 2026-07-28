use super::*;

#[test]
fn registry_rejects_unknown_batches_and_noncanonical_rows() {
    let unknown = parse_registry("acacia-core\tE13").unwrap_err();
    assert!(unknown.contains("unknown batch"), "{unknown}");
    let unsorted = parse_registry("acacia-core\tE9\nacacia-asset\tE10").unwrap_err();
    assert!(unsorted.contains("strictly sorted"), "{unsorted}");
    let duplicate = parse_registry("acacia-core\tE9\nacacia-core\tE10").unwrap_err();
    assert!(duplicate.contains("strictly sorted"), "{duplicate}");
    let extra_column = parse_registry("acacia-core\tE9\textra").unwrap_err();
    assert!(extra_column.contains("noncanonical"), "{extra_column}");
    let invalid_package = parse_registry("acacia_core\tE9").unwrap_err();
    assert!(
        invalid_package.contains("noncanonical"),
        "{invalid_package}"
    );
}

#[test]
fn registry_rejects_missing_packages_but_keeps_completed_assignments() {
    let ledger = "acacia-core:lib\tpending\nacacia-render:lib\tpending";
    let missing = validated_registry("acacia-core\tE9", ledger).unwrap_err();
    assert!(missing.contains("missing="), "{missing}");

    let durable = validated_registry(
        "acacia-cli\tE12\nacacia-core\tE9\nacacia-net\tE11\nacacia-render\tE10",
        "acacia-core:lib\tpending",
    )
    .unwrap();
    assert_eq!(durable.0.len(), 4);
    assert_eq!(durable.1.len(), 1);
}

#[test]
fn deferred_rows_validate_target_classes_and_suffix_axes() {
    let unknown = parse_deferred_targets("acacia-core:mystery:fixture\tpending").unwrap_err();
    assert!(unknown.contains("unknown target class"), "{unknown}");
    let features =
        parse_deferred_targets("acacia-core:test:fixture [required-features=z,a]\tpending")
            .unwrap_err();
    assert!(
        features.contains("noncanonical required features"),
        "{features}"
    );
    parse_deferred_targets(
        "acacia-core:test:fixture [required-features=a] [source-cfg=all(+a,-b)]\tpending",
    )
    .unwrap();
    let duplicate =
        parse_deferred_targets("acacia-core:test:fixture [source-cfg=+a] [source-cfg=-b]\tpending")
            .unwrap_err();
    assert!(duplicate.contains("duplicate"), "{duplicate}");
    let reversed = parse_deferred_targets(
        "acacia-core:test:fixture [source-cfg=+a] [required-features=a]\tpending",
    )
    .unwrap_err();
    assert!(reversed.contains("noncanonical suffix axis"), "{reversed}");
    let malformed =
        parse_deferred_targets("acacia-core:test:fixture [source-cfg=all(+a,)]\tpending")
            .unwrap_err();
    assert!(malformed.contains("noncanonical source cfg"), "{malformed}");
}
