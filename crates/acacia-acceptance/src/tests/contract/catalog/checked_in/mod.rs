use super::*;

#[test]
fn closed_catalog_is_approved_and_has_exact_policy_cardinality() {
    let entries = checked_in_scenario_catalog().entries();
    assert_eq!(entries.len(), 57);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry
                .evidence_policy
                .observation_contract()
                .contracts()
                .len())
            .sum::<usize>(),
        232
    );
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.evidence_policy.negative_control_bindings().len())
            .sum::<usize>(),
        11
    );
    for entry in entries {
        let source = reviewed_source(entry.scenario_id().as_str());
        assert_eq!(entry.review_status(), ScenarioReviewStatus::Approved);
        assert_eq!(
            entry.reviewed_source_path.as_deref(),
            Some(std::path::Path::new(source.path))
        );
        assert_eq!(
            entry.reviewed_source_digest(),
            Some(&EvidenceDigest::from_bytes(source.bytes))
        );
        assert_eq!(
            entry.evidence_id().as_str(),
            format!("acceptance.{}", entry.scenario_id())
        );
        assert_eq!(
            entry.evidence_policy.oracle_id().as_str(),
            entry.scenario_id().as_str()
        );
    }
    assert_checked_in_fixture_authority();
}

fn assert_checked_in_fixture_authority() {
    let actual = checked_in_scenario_catalog()
        .entries()
        .iter()
        .filter_map(|entry| match entry.input_authority() {
            ScenarioInputAuthority::Constructed => None,
            ScenarioInputAuthority::Fixture {
                source_kind,
                name,
                layout,
            } => Some(format!(
                "{}|{}|{}|{}",
                entry.scenario_id(),
                source_kind.as_str(),
                name,
                layout.as_str()
            )),
        })
        .collect::<BTreeSet<_>>();
    let expected = [
        "build-android-staging-001|local|c11_platform_build|project",
        "build-host-invalid-request-001|local|c11_platform_build|project",
        "build-invalid-request-001|local|c11_platform_build|project",
        "build-web-export-001|local|c11_platform_build|project",
        "editor-authoring-action-001|local|editor_authoring|project",
        "editor-hierarchy-invalid-dimension-001|local|c9_hierarchy_ui|project",
        "editor-hierarchy-multiple-roots-001|local|c9_hierarchy_ui|project",
        "editor-history-undo-redo-001|local|editor_authoring|project",
        "editor-malformed-route-rollback-001|local|editor_authoring|project",
        "editor-ndjson-parity-001|local|editor_authoring|project",
        "editor-save-reopen-001|local|editor_authoring|project",
        "import-noop-reimport-001|local|c9_import_workflows|directory",
        "import-rejected-input-001|local|c9_import_workflows|directory",
        "import-settings-reimport-001|local|c9_import_workflows|directory",
        "import-supported-gltf-001|local|c9_import_workflows|directory",
        "managed-abi-marker-001|local|managed_runtime|project",
        "managed-field-boundary-001|local|managed_runtime|project",
        "managed-lifecycle-001|local|managed_runtime|project",
        "managed-sdk-project-pin-001|local|managed_sdk|directory",
        "managed-sdk-provision-001|local|managed_sdk|directory",
        "managed-sdk-rejection-001|local|managed_sdk|directory",
        "managed-sdk-rust-inert-001|local|managed_sdk|directory",
        "package-cycle-rejection-001|local|c11_package_registry|project",
        "package-diamond-resolution-001|local|c11_package_registry|project",
        "runtime-persistence-corrupt-rollback-001|local|persistence_state|project",
        "runtime-persistence-semantic-load-001|local|persistence_state|project",
        "runtime-persistence-semantic-save-001|local|persistence_state|project",
        "runtime-persistence-unsupported-schema-rollback-001|local|persistence_state|project",
        "runtime-physics-frame-partition-001|local|falling_body|project",
        "runtime-physics-zero-gravity-001|local|zero_gravity_body|project",
        "runtime-play-lifecycle-001|shared|sample-core|project",
        "runtime-play-reset-001|local|falling_body|project",
        "runtime-play-smoke-001|shared|sample-core|project",
        "rust-facade-core-001|local|rust_facade|directory",
        "rust-facade-default-001|local|rust_facade|directory",
        "rust-facade-dimension-001|local|rust_facade|directory",
        "rust-facade-dual-dimension-001|local|rust_facade|directory",
        "rust-facade-prerequisites-001|local|rust_facade|directory",
        "rust-facade-surface-001|local|rust_facade|directory",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<BTreeSet<_>>();

    assert_eq!(actual, expected);
    assert_eq!(actual.len(), 39);
    assert_eq!(
        checked_in_scenario_catalog()
            .entries()
            .iter()
            .filter(|entry| {
                matches!(entry.input_authority(), ScenarioInputAuthority::Constructed)
            })
            .count(),
        18
    );
}

#[test]
fn approved_literal_policy_rejects_missing_or_changed_reviewed_source() {
    let approved = checked_in_scenario_catalog().entries()[0].clone();
    let features = crate::load_features(crate::default_features_path()).unwrap();
    let metadata = crate::validate_feature_metadata(&features).unwrap();
    let scenario = metadata
        .iter()
        .find(|scenario| scenario.scenario_id == *approved.scenario_id())
        .unwrap();
    let execution_id = scenario.execution_ids().into_iter().next().unwrap();
    let source = reviewed_source(approved.scenario_id().as_str());
    let source_digest = EvidenceDigest::from_bytes(source.bytes);
    let corpus_digest = EvidenceDigest::from_bytes(b"reviewed corpus candidate");

    let mut missing = approved.clone();
    missing.reviewed_source_path = None;
    assert!(
        missing
            .evidence_authority(
                execution_id.clone(),
                scenario,
                std::path::Path::new(source.path),
                &source_digest,
                &corpus_digest,
            )
            .unwrap_err()
            .contains("approved scenario evidence authority requires a catalog-reviewed source")
    );

    let mut changed = approved;
    changed.reviewed_source_digest = Some(EvidenceDigest::from_bytes(b"changed reviewed source"));
    assert!(
        changed
            .evidence_authority(
                execution_id,
                scenario,
                std::path::Path::new(source.path),
                &source_digest,
                &corpus_digest,
            )
            .unwrap_err()
            .contains("source differs from its catalog review")
    );
}

#[test]
fn critical_negative_control_bindings_match_the_closed_review_packet() {
    let actual = checked_in_scenario_catalog()
        .entries()
        .iter()
        .flat_map(|entry| entry.evidence_policy.negative_control_bindings())
        .map(|binding| {
            let control = binding.negative_control();
            (
                control.id.to_string(),
                control.mutation_id.to_string(),
                control.oracle_id.to_string(),
                binding.oracle_observation_id().to_string(),
            )
        })
        .collect::<BTreeSet<_>>();
    let expected = [
        (
            "persistence-corrupt-rollback",
            "runtime-persistence-corrupt-rollback-001",
            "accepts-malformed-slot",
            "load.error-class",
        ),
        (
            "persistence-corrupt-rollback",
            "runtime-persistence-corrupt-rollback-001",
            "commits-live-state",
            "live-state.projection-digest",
        ),
        (
            "persistence-corrupt-rollback",
            "runtime-persistence-corrupt-rollback-001",
            "rewrites-slot",
            "save-slot.digest",
        ),
        (
            "persistence-unsupported-schema-rollback",
            "runtime-persistence-unsupported-schema-rollback-001",
            "accepts-maximum-schema",
            "load.error-class",
        ),
        (
            "persistence-unsupported-schema-rollback",
            "runtime-persistence-unsupported-schema-rollback-001",
            "commits-live-state",
            "live-state.projection-digest",
        ),
        (
            "persistence-unsupported-schema-rollback",
            "runtime-persistence-unsupported-schema-rollback-001",
            "rewrites-slot",
            "save-slot.digest",
        ),
        (
            "managed-abi-marker",
            "managed-abi-marker-001",
            "wrong-marker",
            "handshake.abi-marker",
        ),
        (
            "managed-abi-marker",
            "managed-abi-marker-001",
            "not-ready",
            "session.readiness",
        ),
        (
            "managed-abi-marker",
            "managed-abi-marker-001",
            "wrong-assembly-provenance",
            "assembly.provenance",
        ),
        (
            "managed-sdk-provision",
            "managed-sdk-provision-001",
            "uses-poison-host",
            "managed-host.executable",
        ),
        (
            "managed-sdk-rejection",
            "managed-sdk-rejection-001",
            "publishes-untrusted-archive",
            "provisioning.rejection",
        ),
    ]
    .map(|(scope, oracle, suffix, observation)| {
        (
            format!("control.{scope}.{suffix}"),
            format!("mutation.{scope}.{suffix}"),
            oracle.to_owned(),
            observation.to_owned(),
        )
    })
    .into_iter()
    .collect::<BTreeSet<_>>();

    assert_eq!(actual, expected);
}
