mod steps;

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_acceptance::{
    checked_in_scenario_catalog, default_features_path, load_features, review_feature_corpus,
    validate_feature_metadata, validate_feature_suite, AcceptanceEnvironment, AcceptanceWorld,
    AutomationMode, ClockControl, ExecutionPartition, ExecutionTarget, FeatureCorpusSnapshot,
    GherkinScenarioId, OracleClass, OracleIndependence, PlatformTarget, RandomnessControl,
    RequirementCriticality, RequirementId, ScenarioAdapter, ScenarioCapability, ScenarioMetadata,
    ScenarioReviewStatus,
};
use cucumber::{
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
}

#[test]
fn checked_in_automated_headless_partition_runs_nothing_while_disputed() {
    let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap();
    let snapshot = FeatureCorpusSnapshot::capture(default_features_path()).unwrap();
    let reviewed = review_feature_corpus(repository_root, snapshot).unwrap();
    let target = ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless);
    assert!(reviewed
        .metadata()
        .iter()
        .all(|scenario| target.matches(scenario)));
    assert!(checked_in_scenario_catalog()
        .entries()
        .iter()
        .all(|entry| entry.review_status() == ScenarioReviewStatus::Disputed));
    let partition = ExecutionPartition::from_reviewed(&reviewed, target).unwrap();
    assert_eq!(partition.target(), target);
    assert!(partition.scenario_ids().is_empty());
    assert!(partition.execution_ids().is_empty());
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
                entry.review_status(),
                entry.reviewed_source_digest().map(ToString::to_string),
            )
        })
        .collect::<BTreeSet<_>>();
    let expected = [
        (
            "runtime-physics-frame-partition-001",
            "runtime.physics.frame-partition-determinism",
            "acceptance.runtime-physics-frame-partition-001",
            ScenarioReviewStatus::Disputed,
            None,
        ),
        (
            "runtime-physics-gravity-001",
            "runtime.physics.deterministic-gravity",
            "acceptance.runtime-physics-gravity-001",
            ScenarioReviewStatus::Disputed,
            None,
        ),
        (
            "runtime-play-reset-001",
            "runtime.play-mode.authored-state-reset",
            "acceptance.runtime-play-reset-001",
            ScenarioReviewStatus::Disputed,
            None,
        ),
        (
            "runtime-play-smoke-001",
            "runtime.play-mode.snapshot",
            "acceptance.runtime-play-smoke-001",
            ScenarioReviewStatus::Disputed,
            None,
        ),
    ]
    .map(|(scenario, requirement, evidence, status, digest)| {
        (
            scenario.to_owned(),
            requirement.to_owned(),
            evidence.to_owned(),
            status,
            digest,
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
                    @requirement:runtime.play-mode.snapshot @criticality:required \
                    @oracle:state-transition @independence:independently-derived \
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
        "physics.feature\t4\tDeterministic physics\tA falling body integrates gravity\truntime-physics-gravity-001\truntime.physics.deterministic-gravity\trequired\tproperty\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "physics.feature\t18\tDeterministic physics\tPartitioning an equal frame count does not change the simulated body state\truntime-physics-frame-partition-001\truntime.physics.frame-partition-determinism\trequired\tmetamorphic\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "smoke.feature\t4\tPlay-mode smoke\tThe core sample loads into play mode and yields a live world\truntime-play-smoke-001\truntime.play-mode.snapshot\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
        "physics.feature\t11\tDeterministic physics\tRe-entering play mode discards state mutated by the prior run\truntime-play-reset-001\truntime.play-mode.authored-state-reset\trequired\tstate-transition\tindependently-derived\tautomated\ttimestep:1/60\tnone\theadless\t-\truntime-play\t-\tordinary",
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
        "Feature: Outline lock\n\n  @scenario:runtime-physics-gravity-001 \
         @requirement:runtime.physics.deterministic-gravity @criticality:required \
         @oracle:property @independence:independently-derived @automation:automated \
         @timestep:1/60 @randomness:none @environment:headless @adapter:runtime-play\n  \
         Scenario Outline: Case lock\n    Given a prepared body\n    When gravity is <force>\n    \
         Then the state is observed\n\n    Examples:\n{gap_before_table}      \
         | case_id | force |\n{rows}"
    );
    let mut feature = Feature::parse(source, GherkinEnv::default()).unwrap();
    feature.path = Some(PathBuf::from("outline-lock.feature"));
    let metadata = validate_feature_metadata(&[feature]).unwrap();
    metadata_record(&metadata[0])
}
