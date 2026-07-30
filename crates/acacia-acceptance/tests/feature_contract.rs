mod steps;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_acceptance::{
    checked_in_scenario_catalog, default_features_path, default_local_fixtures_path,
    default_shared_samples_path, load_features, resolve_scenario_fixtures, review_feature_corpus,
    validate_feature_metadata, validate_feature_suite, AcceptanceEnvironment, AcceptanceWorld,
    AutomationMode, ClockControl, ExecutionPartition, ExecutionTarget, FeatureCorpusSnapshot,
    GherkinScenarioId, OracleClass, OracleIndependence, PlatformTarget, RandomnessControl,
    RequirementCriticality, RequirementId, ScenarioAdapter, ScenarioCapability, ScenarioMetadata,
    ScenarioReviewStatus,
};
use cucumber::{
    feature::Ext as _,
    gherkin::{Feature, GherkinEnv},
    World,
};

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
    assert!(reviewed
        .metadata()
        .iter()
        .all(|scenario| { targets.iter().any(|target| target.matches(scenario)) }));
    assert!(checked_in_scenario_catalog()
        .entries()
        .iter()
        .all(
            |entry| entry.review_status() == ScenarioReviewStatus::Approved
                && entry.reviewed_source_digest().is_some()
        ));
    let fixtures = resolve_scenario_fixtures(
        &reviewed,
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    )
    .unwrap();
    assert_eq!(fixtures.len(), 28);
    assert_eq!(fixtures["runtime-play-reset-001"].name, "falling_body");
    assert_eq!(fixtures["runtime-play-lifecycle-001"].name, "core");
    assert_eq!(
        fixtures["import-supported-gltf-001"].name,
        "c9_import_workflows"
    );
    assert!(fixtures["import-supported-gltf-001"]
        .files
        .iter()
        .any(|file| file.relative_path == "reviewed-textured.gltf"));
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
        ("gpu-quadrant-readback-001", "render.gpu.quadrant-readback"),
        ("gpu-resize-integrity-001", "render.gpu.resize-integrity"),
        (
            "build-invalid-request-001",
            "build.request.invalid-rollback",
        ),
        ("build-android-staging-001", "build.android.staging"),
        ("build-web-export-001", "build.web.export"),
        (
            "package-diamond-resolution-001",
            "packages.resolution.diamond",
        ),
        ("package-cycle-rejection-001", "packages.resolution.cycle"),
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
    assert_eq!(metadata.len(), 44);
    assert_eq!(
        metadata
            .iter()
            .map(|scenario| scenario.execution_ids().len())
            .sum::<usize>(),
        54,
        "the 44 scenario definitions must expand to exactly 54 executable cases"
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

fn assert_closed_schema_lock(metadata: &[ScenarioMetadata]) -> Result<(), String> {
    let expected = [
        "asset_lifecycle.feature\t19\tRuntime asset lifecycle\tReload uses the loader catalogued for the asset suffix\tasset-reload-loader-selection-001\truntime.assets.reload-loader-selection\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tasset-server\t-\tordinary",
        "asset_lifecycle.feature\t31\tRuntime asset lifecycle\tAn incompatible reload preserves the prior loaded content\tasset-failed-reload-preservation-001\truntime.assets.failed-reload-preservation\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tasset-server\t-\tordinary",
        "asset_lifecycle.feature\t8\tRuntime asset lifecycle\tSynchronous and asynchronous loads match the reviewed diamond graph\tasset-sync-async-parity-001\truntime.assets.sync-async-parity\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tasset-server\t-\tordinary",
        "build_platform.feature\t27\tBuild and platform packaging\tAndroid arm64 packaging stages the exact producer artifacts\tbuild-android-staging-001\tbuild.android.staging\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\tplatform\tandroid-arm64\tplatform-build\tcomplete-descendant-containment,android-toolchain\tordinary",
        "build_platform.feature\t40\tBuild and platform packaging\tA Web release bundle exposes the real runtime entry and exact producer inventory\tbuild-web-export-001\tbuild.web.export\trequired\tstructural-inspection\tindependently-derived\tautomated\tnone\tnone\tplatform\tweb-wasm32\tplatform-build\tcomplete-descendant-containment,web-toolchain\tordinary",
        "build_platform.feature\t9\tBuild and platform packaging\tInvalid build requests fail before publishing any output\tbuild-invalid-request-001\tbuild.request.invalid-rollback\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment\tinvalid-profile@2,invalid-target@1",
        "editor_hierarchy.feature\t22\tUnix editor hierarchy UI\tA mixed-dimension hierarchy drop is rejected atomically\teditor-hierarchy-invalid-dimension-001\teditor.hierarchy.invalid-dimension\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-ui\tunix-editor-host,complete-descendant-containment\tordinary",
        "editor_hierarchy.feature\t9\tUnix editor hierarchy UI\tDragging a child before its parent promotes it to an ordered root\teditor-hierarchy-multiple-roots-001\teditor.hierarchy.multiple-roots\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-ui\tunix-editor-host,complete-descendant-containment\tordinary",
        "editor_session.feature\t28\tUnix editor sessions\tUndo and redo preserve one transaction identity\teditor-history-undo-redo-001\teditor.history.undo-redo\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session\tunix-editor-host\tordinary",
        "editor_session.feature\t40\tUnix editor sessions\tSaving and reopening preserves reviewed disk bytes and semantics\teditor-save-reopen-001\teditor.session.save-reopen\trequired\tround-trip\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session\tunix-editor-host\tordinary",
        "editor_session.feature\t53\tUnix editor sessions\tDirect control and one long-lived NDJSON process match the reviewed sequence\teditor-ndjson-parity-001\teditor.session.ndjson-parity\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session,editor-ndjson-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "editor_session.feature\t67\tUnix editor sessions\tA malformed NDJSON rename request leaves every editor projection unchanged\teditor-malformed-route-rollback-001\teditor.route.malformed-rollback\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session,editor-ndjson-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "editor_session.feature\t9\tUnix editor sessions\tEach editor authoring action has its own reviewed transition\teditor-authoring-action-001\teditor.authoring.actions\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\teditor-session\tunix-editor-host\tcreate-top-level-node@1,disable-camera@4,enable-disabled-root@5,rename-camera@3,select-camera@2",
        "gpu_readback.feature\t22\tLow-level GPU texture readback\tReplacing a TextureStore target exposes no stale pre-replacement data\tgpu-resize-integrity-001\trender.gpu.resize-integrity\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\tgpu\t-\tgpu-readback\tgpu,complete-descendant-containment\tordinary",
        "gpu_readback.feature\t9\tLow-level GPU texture readback\tAn RGBA8 quadrant texture matches the independent CPU byte reference\tgpu-quadrant-readback-001\trender.gpu.quadrant-readback\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\tgpu\t-\tgpu-readback\tgpu,complete-descendant-containment\tordinary",
        "import_workflows.feature\t22\tUnix editor import workflows\tRejected model inputs publish no import state\timport-rejected-input-001\teditor.import.rejection\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\timport-process\tunix-editor-host,complete-descendant-containment\tmalformed-gltf@2,missing-dependency@3,unsupported-extension@1",
        "import_workflows.feature\t41\tUnix editor import workflows\tChanging terrain settings republishes the same asset identity with new output\timport-settings-reimport-001\teditor.import.settings-reimport\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\teditor\t-\timport-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "import_workflows.feature\t55\tUnix editor import workflows\tAn unchanged terrain reimport preserves every publication identity\timport-noop-reimport-001\teditor.import.noop-reimport\trequired\tmetamorphic\tindependently-derived\tautomated\tnone\tnone\teditor\t-\timport-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "import_workflows.feature\t9\tUnix editor import workflows\tA textured glTF matches its hand-authored import projection\timport-supported-gltf-001\teditor.import.supported-gltf\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\teditor\t-\timport-process\tunix-editor-host,complete-descendant-containment\tordinary",
        "input_ui.feature\t20\tRuntime input and semantic UI\tA malformed custom input payload leaves frame state unchanged\truntime-input-malformed-rollback-001\truntime.input.malformed-rollback\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\tinput-frame\t-\tordinary",
        "input_ui.feature\t31\tRuntime input and semantic UI\tSemantic UI dispatch matches the reviewed geometry and focus model\truntime-ui-semantic-hit-testing-001\truntime.ui.semantic-hit-testing\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tsemantic-ui\t-\tancestor-clipping@1,disabled-state@3,focus-routing@4,z-order@2",
        "input_ui.feature\t8\tRuntime input and semantic UI\tSpace routes only to Jump on the reviewed input frames\truntime-input-frame-routing-001\truntime.input.frame-routing\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\tinput-frame\t-\tordinary",
        "managed_runtime.feature\t22\tManaged runtime boundaries\tA real managed script follows the reviewed two-frame self-destroy lifecycle\tmanaged-lifecycle-001\tmanaged.runtime.lifecycle\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\tmanaged\t-\tmanaged-coreclr\tcomplete-descendant-containment,native-ffi,dotnet\tordinary",
        "managed_runtime.feature\t35\tManaged runtime boundaries\tManaged scalar and string fields cross the public registration boundary exactly\tmanaged-field-boundary-001\tmanaged.runtime.field-boundary\trequired\texternal-conformance\tindependently-derived\tautomated\tnone\tnone\tmanaged\t-\tmanaged-coreclr\tcomplete-descendant-containment,native-ffi,dotnet\tordinary",
        "managed_runtime.feature\t9\tManaged runtime boundaries\tManaged play reports the reviewed ABI marker from the real editor assembly\tmanaged-abi-marker-001\tmanaged.runtime.abi-marker\tcritical\texternal-conformance\tindependently-derived\tautomated\tnone\tnone\tmanaged\t-\tmanaged-coreclr\tcomplete-descendant-containment,native-ffi,dotnet\tordinary",
        "native_scripting.feature\t21\tNative scripting boundaries\tAn unroutable authored script reports once without stopping later systems\truntime-unroutable-script-001\truntime.scripting.unroutable-diagnostic\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "native_scripting.feature\t35\tNative scripting boundaries\tA typed native attachment failure retries on the next frame\truntime-native-attachment-retry-001\truntime.scripting.attachment-retry\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\tcomplete-descendant-containment,native-ffi\tordinary",
        "native_scripting.feature\t9\tNative scripting boundaries\tA real native script follows the reviewed self-destroy lifecycle\truntime-native-script-lifecycle-001\truntime.scripting.native-lifecycle\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\tcomplete-descendant-containment,native-ffi\tordinary",
        "navigation.feature\t8\tNavigation query reference model\tSub-unit area costs select the independent Dijkstra route\truntime-navigation-sub-unit-costs-001\truntime.navigation.sub-unit-area-costs\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tnavigation-query\t-\tordinary",
        "network_replication.feature\t8\tDeterministic network replication\tOne deterministic loopback tick applies exactly one reviewed component delta\truntime-network-loopback-replication-001\truntime.network.loopback-replication\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\tnetwork\t-\truntime-play,loopback\t-\tordinary",
        "package_resolution.feature\t22\tImmutable local package resolution\tA local package cycle fails without publication\tpackage-cycle-rejection-001\tpackages.resolution.cycle\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment\tordinary",
        "package_resolution.feature\t9\tImmutable local package resolution\tA local diamond resolves to one reviewed shared dependency\tpackage-diamond-resolution-001\tpackages.resolution.diamond\trequired\treference-model\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tcli-process\tcomplete-descendant-containment\tordinary",
        "persistence.feature\t20\tRuntime persistence\tLoading an independently authored save replaces live sentinel values\truntime-persistence-semantic-load-001\truntime.persistence.semantic-load\trequired\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tpersistence-store\t-\tordinary",
        "persistence.feature\t31\tRuntime persistence\tCorrupt save data leaves live state and slot bytes unchanged\truntime-persistence-corrupt-rollback-001\truntime.persistence.corrupt-rollback\tcritical\tstate-transition\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tpersistence-store\t-\tordinary",
        "persistence.feature\t44\tRuntime persistence\tA structurally valid unsupported save schema rolls back atomically\truntime-persistence-unsupported-schema-rollback-001\truntime.persistence.unsupported-schema-rollback\tcritical\texternal-conformance\tindependently-derived\tautomated\tnone\tnone\theadless\t-\tpersistence-store\t-\tordinary",
        "persistence.feature\t8\tRuntime persistence\tSaving publishes the reviewed semantic state without mutating live state\truntime-persistence-semantic-save-001\truntime.persistence.semantic-save\trequired\texternal-conformance\tindependently-derived\tautomated\twall\tnone\theadless\t-\tpersistence-store\t-\tordinary",
        "platform_runtime.feature\t22\tTier-two runtime launches\tThe iOS runtime emits the reviewed three-frame semantic probe\tplatform-ios-runtime-launch-001\truntime.platform.ios-launch\trequired\texternal-conformance\tindependently-derived\tautomated\ttimestep:1/60\tnone\tplatform\tios\tplatform-build\tcomplete-descendant-containment,target-device\tordinary",
        "platform_runtime.feature\t35\tTier-two runtime launches\tThe Android runtime emits the reviewed three-frame semantic probe\tplatform-android-runtime-launch-001\truntime.platform.android-launch\trequired\texternal-conformance\tindependently-derived\tautomated\ttimestep:1/60\tnone\tplatform\tandroid\tplatform-build\tcomplete-descendant-containment,target-device\tordinary",
        "platform_runtime.feature\t9\tTier-two runtime launches\tThe Windows runtime emits the reviewed three-frame semantic probe\tplatform-windows-runtime-launch-001\truntime.platform.windows-launch\trequired\texternal-conformance\tindependently-derived\tautomated\ttimestep:1/60\tnone\tplatform\twindows\tplatform-build\tcomplete-descendant-containment,target-device\tordinary",
        "runtime_physics.feature\t19\tRuntime physics invariants\tA free body under zero gravity retains its authored transform\truntime-physics-zero-gravity-001\truntime.physics.zero-gravity-invariant\trequired\tmetamorphic\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "runtime_physics.feature\t8\tRuntime physics invariants\tPartitioning an equal fixed-frame count preserves the public projection\truntime-physics-frame-partition-001\truntime.physics.frame-partition-determinism\trequired\tmetamorphic\timplementation-coupled\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "runtime_play.feature\t20\tRuntime play sessions\tA fresh play session discards state from the prior session\truntime-play-reset-001\truntime.play-mode.authored-state-reset\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "runtime_play.feature\t33\tRuntime play sessions\tOne complete play lifecycle follows the reviewed state sequence\truntime-play-lifecycle-001\truntime.play-mode.lifecycle\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "runtime_play.feature\t8\tRuntime play sessions\tThe shared core sample matches its reviewed frame-five projection\truntime-play-smoke-001\truntime.play-mode.snapshot\tadvisory\tstructural-inspection\timplementation-coupled\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
    ];
    let mut actual = metadata.iter().map(metadata_record).collect::<Vec<_>>();
    actual.sort();
    let mut expected = expected.map(str::to_owned).to_vec();
    expected.sort();
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "checked-in acceptance metadata differs from closed-schema lock: \
             expected={expected:?}, actual={actual:?}"
        ))
    }
}

fn metadata_record(metadata: &ScenarioMetadata) -> String {
    let criticality = match metadata.criticality {
        RequirementCriticality::Advisory => "advisory",
        RequirementCriticality::Required => "required",
        RequirementCriticality::Critical => "critical",
    };
    let independence = match metadata.oracle_independence {
        OracleIndependence::ImplementationCoupled => "implementation-coupled",
        OracleIndependence::IndependentlyDerived => "independently-derived",
        OracleIndependence::ExternalAuthority => "external-authority",
        OracleIndependence::IndependentHumanJudgment => "independent-human-judgment",
    };
    let randomness = match metadata.randomness {
        RandomnessControl::None => "none".to_owned(),
        RandomnessControl::Seed(seed) => format!("seed:{seed}"),
    };
    let adapters = metadata
        .adapters
        .iter()
        .map(|value| value.as_str())
        .collect::<Vec<_>>()
        .join(",");
    let capabilities = if metadata.capabilities.is_empty() {
        "-".to_owned()
    } else {
        metadata
            .capabilities
            .iter()
            .map(|value| value.as_str())
            .collect::<Vec<_>>()
            .join(",")
    };
    let mut cases = metadata
        .cases
        .iter()
        .map(|case| format!("{}@{}", case.case_id(), case.row_ordinal()))
        .collect::<Vec<_>>();
    cases.sort();
    let cases = if cases.is_empty() {
        "ordinary".to_owned()
    } else {
        cases.join(",")
    };
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        metadata
            .source_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap(),
        metadata.source_line,
        metadata.feature,
        metadata.scenario,
        metadata.scenario_id,
        metadata.requirement_id,
        criticality,
        metadata.oracle_class.as_str(),
        independence,
        metadata.automation.as_str(),
        metadata.clock.evidence_field(),
        randomness,
        metadata.environment.as_str(),
        metadata.platform_target.map_or("-", PlatformTarget::as_str),
        adapters,
        capabilities,
        cases,
    )
}

fn outline_metadata_record(gap_before_table: &str, rows: &str) -> String {
    let source = format!(
        "Feature: Outline lock\n\n  @scenario:runtime-ui-semantic-hit-testing-001 \
         @requirement:runtime.ui.semantic-hit-testing @criticality:required \
         @oracle:reference-model @independence:independently-derived @automation:automated \
         @clock:none @randomness:none @environment:headless @adapter:semantic-ui\n  \
         Scenario Outline: Case lock\n    Given a prepared body\n    When gravity is <force>\n    \
         Then the state is observed\n\n    Examples:\n{gap_before_table}      \
         | case_id | force |\n{rows}"
    );
    let mut feature = Feature::parse(source, GherkinEnv::default()).unwrap();
    feature.path = Some(PathBuf::from("outline-lock.feature"));
    let metadata = validate_feature_metadata(&[feature]).unwrap();
    metadata_record(&metadata[0])
}
