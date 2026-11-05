mod schema_lock;
#[path = "../steps/mod.rs"]
mod steps;

use schema_lock::{assert_closed_schema_lock, outline_metadata_record};

use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_acceptance::{
    AcceptanceEnvironment, AcceptanceWorld, AutomationMode, ClockControl, ExecutionPartition,
    ExecutionTarget, FeatureCorpusSnapshot, GherkinScenarioId, OracleClass, OracleIndependence,
    PlatformTarget, RandomnessControl, RequirementCriticality, RequirementId, ScenarioAdapter,
    ScenarioCapability, ScenarioMetadata, ScenarioReviewStatus, checked_in_scenario_catalog,
    default_features_path, default_local_fixtures_path, default_shared_samples_path, load_features,
    resolve_scenario_fixtures, review_feature_corpus, validate_feature_metadata,
    validate_feature_suite,
};
use cucumber::{World, feature::Ext as _};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[test]
fn checked_in_features_satisfy_closed_schema_and_exact_step_matches() {
    let features =
        load_features(default_features_path()).expect("checked-in Gherkin features must parse");
    let metadata = validate_feature_suite(&features, &AcceptanceWorld::collection())
        .expect("checked-in Gherkin features must satisfy the acceptance contract");
    assert!(
        !metadata.is_empty(),
        "the checked-in acceptance contract must contain at least one scenario"
    );
    let expanded = features
        .iter()
        .cloned()
        .map(|feature| feature.expand_examples())
        .collect::<Result<Vec<_>, _>>()
        .expect("checked-in Scenario Outlines must expand");
    acacia_acceptance::validate_step_definitions(&expanded, &AcceptanceWorld::collection())
        .expect("expanded checked-in steps must retain exact executable definitions");
}

#[test]
fn checked_in_automated_partitions_exactly_cover_the_approved_corpus() {
    let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap();
    let snapshot = FeatureCorpusSnapshot::capture(default_features_path()).unwrap();
    let reviewed = review_feature_corpus(repository_root, snapshot).unwrap();
    let targets = reviewed
        .metadata()
        .iter()
        .map(|scenario| match scenario.platform_target {
            Some(platform_target) => {
                ExecutionTarget::for_platform(scenario.automation, platform_target)
            }
            None => ExecutionTarget::new(scenario.automation, scenario.environment),
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(targets.len(), 10);
    assert!(
        reviewed
            .metadata()
            .iter()
            .all(|scenario| { targets.iter().any(|target| target.matches(scenario)) })
    );
    assert!(
        checked_in_scenario_catalog()
            .entries()
            .iter()
            .all(
                |entry| entry.review_status() == ScenarioReviewStatus::Approved
                    && entry.reviewed_source_digest().is_some()
            )
    );
    let fixtures = resolve_scenario_fixtures(
        &reviewed,
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    )
    .unwrap();
    assert_eq!(fixtures.len(), 39);
    assert_eq!(fixtures["runtime-play-reset-001"].name, "falling_body");
    assert_eq!(fixtures["runtime-play-lifecycle-001"].name, "sample-core");
    assert_eq!(
        fixtures["import-supported-gltf-001"].name,
        "c9_import_workflows"
    );
    assert!(
        fixtures["import-supported-gltf-001"]
            .files
            .iter()
            .any(|file| file.relative_path == "reviewed-textured.gltf")
    );
    assert_eq!(fixtures["rust-facade-core-001"].name, "rust_facade");
    assert!(
        fixtures["rust-facade-core-001"]
            .files
            .iter()
            .any(|file| file.relative_path == "Cargo.toml.template")
    );
    assert_eq!(fixtures["managed-sdk-project-pin-001"].name, "managed_sdk");
    assert!(
        fixtures["managed-sdk-project-pin-001"]
            .files
            .iter()
            .any(|file| file.relative_path == "dotnet-10.0.403.sh")
    );
    assert!(
        fixtures["managed-sdk-provision-001"]
            .files
            .iter()
            .any(|file| file.relative_path == "managed-project/acacia.toml")
    );
    assert!(
        fixtures["managed-sdk-provision-001"]
            .files
            .iter()
            .any(|file| {
                file.relative_path
                    == "managed-project/assets/scripts/csharp/ManagedSdkFixture.csproj"
            })
    );
    assert!(
        fixtures["managed-sdk-provision-001"]
            .files
            .iter()
            .any(|file| file.relative_path
                == "managed-project/assets/scripts/csharp/FixtureEntry.cs")
    );
    for target in targets {
        let partition = ExecutionPartition::from_reviewed(&reviewed, target).unwrap();
        assert_eq!(partition.target(), target);
        let expected_scenarios = reviewed
            .metadata()
            .iter()
            .filter(|scenario| target.matches(scenario))
            .map(|scenario| scenario.scenario_id.to_string())
            .collect::<BTreeSet<_>>();
        let expected_executions = reviewed
            .metadata()
            .iter()
            .filter(|scenario| target.matches(scenario))
            .flat_map(ScenarioMetadata::execution_ids)
            .collect::<BTreeSet<_>>();
        assert_eq!(partition.scenario_ids(), &expected_scenarios);
        assert_eq!(partition.execution_ids(), &expected_executions);
    }
}

#[test]
fn scenario_catalog_and_feature_inventory_match() {
    let features =
        load_features(default_features_path()).expect("checked-in Gherkin features must parse");
    let metadata = validate_feature_metadata(&features)
        .expect("checked-in Gherkin metadata must satisfy the closed scenario catalog");
    let catalog = checked_in_scenario_catalog();
    let actual = metadata
        .iter()
        .map(|scenario| {
            let entry = catalog
                .entries()
                .iter()
                .find(|entry| entry.scenario_id() == &scenario.scenario_id)
                .expect("validated feature metadata is bound to a catalog entry");
            (
                scenario.scenario_id.to_string(),
                scenario.requirement_id.to_string(),
                entry.evidence_id().to_string(),
            )
        })
        .collect::<BTreeSet<_>>();
    let expected = [
        ("runtime-play-smoke-001", "runtime.play-mode.snapshot"),
        (
            "runtime-play-reset-001",
            "runtime.play-mode.authored-state-reset",
        ),
        ("runtime-play-lifecycle-001", "runtime.play-mode.lifecycle"),
        (
            "runtime-physics-frame-partition-001",
            "runtime.physics.frame-partition-determinism",
        ),
        (
            "runtime-physics-zero-gravity-001",
            "runtime.physics.zero-gravity-invariant",
        ),
        (
            "asset-sync-async-parity-001",
            "runtime.assets.sync-async-parity",
        ),
        (
            "asset-reload-loader-selection-001",
            "runtime.assets.reload-loader-selection",
        ),
        (
            "asset-failed-reload-preservation-001",
            "runtime.assets.failed-reload-preservation",
        ),
        (
            "runtime-native-script-lifecycle-001",
            "runtime.scripting.native-lifecycle",
        ),
        (
            "runtime-unroutable-script-001",
            "runtime.scripting.unroutable-diagnostic",
        ),
        (
            "runtime-native-attachment-retry-001",
            "runtime.scripting.attachment-retry",
        ),
        (
            "runtime-persistence-semantic-save-001",
            "runtime.persistence.semantic-save",
        ),
        (
            "runtime-persistence-semantic-load-001",
            "runtime.persistence.semantic-load",
        ),
        (
            "runtime-persistence-corrupt-rollback-001",
            "runtime.persistence.corrupt-rollback",
        ),
        (
            "runtime-persistence-unsupported-schema-rollback-001",
            "runtime.persistence.unsupported-schema-rollback",
        ),
        (
            "runtime-network-loopback-replication-001",
            "runtime.network.loopback-replication",
        ),
        (
            "runtime-navigation-sub-unit-costs-001",
            "runtime.navigation.sub-unit-area-costs",
        ),
        (
            "runtime-input-frame-routing-001",
            "runtime.input.frame-routing",
        ),
        (
            "runtime-input-malformed-rollback-001",
            "runtime.input.malformed-rollback",
        ),
        (
            "runtime-ui-semantic-hit-testing-001",
            "runtime.ui.semantic-hit-testing",
        ),
        ("editor-authoring-action-001", "editor.authoring.actions"),
        ("editor-history-undo-redo-001", "editor.history.undo-redo"),
        ("editor-save-reopen-001", "editor.session.save-reopen"),
        ("editor-ndjson-parity-001", "editor.session.ndjson-parity"),
        (
            "editor-malformed-route-rollback-001",
            "editor.route.malformed-rollback",
        ),
        (
            "editor-hierarchy-multiple-roots-001",
            "editor.hierarchy.multiple-roots",
        ),
        (
            "editor-hierarchy-invalid-dimension-001",
            "editor.hierarchy.invalid-dimension",
        ),
        ("import-supported-gltf-001", "editor.import.supported-gltf"),
        ("import-rejected-input-001", "editor.import.rejection"),
        (
            "import-settings-reimport-001",
            "editor.import.settings-reimport",
        ),
        ("import-noop-reimport-001", "editor.import.noop-reimport"),
        ("managed-abi-marker-001", "managed.runtime.abi-marker"),
        ("managed-lifecycle-001", "managed.runtime.lifecycle"),
        (
            "managed-field-boundary-001",
            "managed.runtime.field-boundary",
        ),
        ("managed-sdk-project-pin-001", "managed.sdk.project-pin"),
        (
            "managed-sdk-provision-001",
            "managed.sdk.acacia-owned-provisioning",
        ),
        (
            "managed-sdk-rejection-001",
            "managed.sdk.untrusted-archive-rejection",
        ),
        (
            "managed-sdk-rust-inert-001",
            "managed.sdk.rust-project-inert",
        ),
        ("gpu-quadrant-readback-001", "render.gpu.quadrant-readback"),
        ("gpu-resize-integrity-001", "render.gpu.resize-integrity"),
        (
            "build-invalid-request-001",
            "build.request.invalid-rollback",
        ),
        (
            "build-host-invalid-request-001",
            "build.host.invalid-rollback",
        ),
        ("build-android-staging-001", "build.android.staging"),
        ("build-web-export-001", "build.web.export"),
        ("build-nostd-desktop-001", "build.nostd.desktop-packaging"),
        ("build-nostd-bare-001", "build.nostd.bare-packaging"),
        (
            "package-diamond-resolution-001",
            "packages.resolution.diamond",
        ),
        ("package-cycle-rejection-001", "packages.resolution.cycle"),
        ("rust-facade-core-001", "rust.facade.core-only"),
        ("rust-facade-default-001", "rust.facade.default-selection"),
        (
            "rust-facade-dimension-001",
            "rust.facade.dimension-isolation",
        ),
        (
            "rust-facade-prerequisites-001",
            "rust.facade.package-prerequisites",
        ),
        ("rust-facade-surface-001", "rust.facade.complete-surface"),
        (
            "rust-facade-dual-dimension-001",
            "rust.facade.dual-dimension-runtime",
        ),
        (
            "platform-windows-runtime-launch-001",
            "runtime.platform.windows-launch",
        ),
        (
            "platform-ios-runtime-launch-001",
            "runtime.platform.ios-launch",
        ),
        (
            "platform-android-runtime-launch-001",
            "runtime.platform.android-launch",
        ),
    ]
    .map(|(scenario, requirement)| {
        (
            scenario.to_owned(),
            requirement.to_owned(),
            format!("acceptance.{scenario}"),
        )
    })
    .into_iter()
    .collect::<BTreeSet<_>>();

    assert_eq!(actual, expected);
    assert_eq!(
        metadata.len(),
        catalog.entries().len(),
        "the feature inventory and closed scenario catalog must have the same cardinality"
    );
    assert_eq!(metadata.len(), 57);
    assert_eq!(
        metadata
            .iter()
            .map(|scenario| scenario.execution_ids().len())
            .sum::<usize>(),
        85,
        "the 57 scenario definitions must expand to exactly 85 executable cases"
    );
}

#[test]
fn checked_in_metadata_matches_the_exact_closed_schema_lock() {
    let features = load_features(default_features_path()).unwrap();
    let metadata = validate_feature_metadata(&features).unwrap();
    assert_closed_schema_lock(&metadata).unwrap();

    let mut mutations = Vec::new();
    let mut changed = metadata.clone();
    changed[0].feature = "Relabeled feature".to_owned();
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].scenario = "Relabeled scenario".to_owned();
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].scenario_id = GherkinScenarioId::parse("relabelled-scenario-001").unwrap();
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].requirement_id = RequirementId::parse("runtime.relabelled.requirement").unwrap();
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].criticality = RequirementCriticality::Advisory;
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].oracle_class = OracleClass::RoundTrip;
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].oracle_independence = OracleIndependence::ImplementationCoupled;
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].environment = AcceptanceEnvironment::Managed;
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].automation = AutomationMode::Manual;
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].randomness = RandomnessControl::Seed(7);
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].clock = ClockControl::Wall;
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].platform_target = Some(PlatformTarget::Windows);
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].adapters.insert(ScenarioAdapter::Loopback);
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].capabilities.insert(ScenarioCapability::Gpu);
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].source_line += 1;
    mutations.push(changed);
    let mut changed = metadata;
    changed[0].source_path.set_file_name("relabeled.feature");
    mutations.push(changed);

    for mutation in mutations {
        assert!(
            assert_closed_schema_lock(&mutation).is_err(),
            "every formal metadata relabel must break the closed-schema lock"
        );
    }
}

#[test]
fn closed_schema_lock_binds_outline_case_membership_labels_and_row_ordinals() {
    let baseline = outline_metadata_record(
        "",
        "      | first-case  | low   |\n      | second-case | high  |\n",
    );
    let added = outline_metadata_record(
        "",
        "      | first-case  | low   |\n      | second-case | high  |\n      \
         | third-case  | other |\n",
    );
    let removed = outline_metadata_record("", "      | first-case | low |\n");
    let relabelled = outline_metadata_record(
        "",
        "      | relabelled-case | low  |\n      | second-case     | high |\n",
    );
    let reordered = outline_metadata_record(
        "",
        "      | second-case | high |\n      | first-case  | low  |\n",
    );
    let separated = outline_metadata_record(
        "",
        "      | first-case  | low   |\n      # comment between rows\n\n      \
         | second-case | high  |\n",
    );

    assert!(baseline.contains("first-case@"));
    assert!(baseline.contains("second-case@"));
    for drift in [added, removed, relabelled, reordered] {
        assert_ne!(
            drift, baseline,
            "case additions, removals, relabels, and row-ordinal drift must alter the lock record"
        );
    }
    assert_eq!(
        separated, baseline,
        "blank and comment separators must not fabricate physical row provenance"
    );
}

#[test]
fn immutable_feature_snapshot_preserves_same_metadata_same_line_step_mutation_boundary() {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let directory = std::env::temp_dir().join(format!(
        "acacia-feature-identity-{}-{sequence}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let path = directory.join("identity.feature");
    let original = "Feature: Identity\n\n  @scenario:runtime-play-smoke-001 \
                    @requirement:runtime.play-mode.snapshot @criticality:advisory \
                    @oracle:structural-inspection @independence:implementation-coupled \
                    @automation:automated @environment:headless @randomness:none \
                    @timestep:1/60 @adapter:runtime-play\n  \
                    Scenario: Feature identity\n    Given a stable setup\n    \
                    When the identity snapshot is captured\n    Then the original body\n";
    fs::write(&path, original).unwrap();
    let before = FeatureCorpusSnapshot::capture(&path).unwrap();
    let before_metadata = validate_feature_metadata(before.features()).unwrap();

    fs::write(
        &path,
        original.replace("the original body", "the mutated body"),
    )
    .unwrap();
    let after = FeatureCorpusSnapshot::capture(&path).unwrap();
    let after_metadata = validate_feature_metadata(after.features()).unwrap();
    assert_eq!(
        before_metadata, after_metadata,
        "the mutation control must preserve formal tags and source lines"
    );
    assert_ne!(
        before.digest(),
        after.digest(),
        "step-body mutation must change the immutable corpus identity"
    );
    assert_eq!(
        before.features()[0].scenarios[0].steps[2].value,
        "the original body"
    );
    assert_eq!(
        after.features()[0].scenarios[0].steps[2].value,
        "the mutated body"
    );

    fs::remove_file(path).unwrap();
    fs::remove_dir(directory).unwrap();
}

#[test]
fn feature_corpus_digest_is_independent_of_checkout_location() {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let first = std::env::temp_dir().join(format!(
        "acacia-feature-location-first-{}-{sequence}",
        std::process::id()
    ));
    let second = std::env::temp_dir().join(format!(
        "acacia-feature-location-second-{}-{sequence}",
        std::process::id()
    ));
    fs::create_dir_all(first.join("nested")).unwrap();
    fs::create_dir_all(second.join("nested")).unwrap();
    let source = "Feature: Portable identity\n\n  Scenario: Same bytes\n    Given a setup\n    \
                  When an action runs\n    Then a result is observed\n";
    fs::write(first.join("nested/portable.feature"), source).unwrap();
    fs::write(second.join("nested/portable.feature"), source).unwrap();

    let first_snapshot = FeatureCorpusSnapshot::capture(&first).unwrap();
    let second_snapshot = FeatureCorpusSnapshot::capture(&second).unwrap();

    assert_ne!(
        first_snapshot.features()[0].path,
        second_snapshot.features()[0].path
    );
    assert_eq!(first_snapshot.digest(), second_snapshot.digest());
    fs::remove_dir_all(first).unwrap();
    fs::remove_dir_all(second).unwrap();
}
