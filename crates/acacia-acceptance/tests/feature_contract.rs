mod steps;

use std::{
    collections::BTreeSet,
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_acceptance::{
    default_features_path, identify_feature_files, load_features, revalidate_feature_files,
    validate_feature_metadata, validate_feature_suite, AcceptanceEnvironment, AcceptanceWorld,
    ExecutionClass, ExecutionPartition, OracleClass, OracleIndependence, RequirementCriticality,
    RequirementId, ScenarioMetadata,
};
use cucumber::World;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[test]
fn checked_in_features_have_qualified_metadata_and_exact_step_matches() {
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
fn deterministic_dev_filter_selects_the_exact_checked_in_scenarios() {
    let features =
        load_features(default_features_path()).expect("checked-in Gherkin features must parse");
    let metadata = validate_feature_suite(&features, &AcceptanceWorld::collection())
        .expect("filter selection is meaningful only for a valid feature corpus");
    let partition = ExecutionPartition::from_metadata(&metadata, ExecutionClass::Deterministic)
        .expect("the deterministic partition must not be empty");
    let mut selected = BTreeSet::new();

    for feature in &features {
        for scenario in &feature.scenarios {
            if partition.matches_tags(&scenario.tags) {
                selected.insert(scenario_id(&scenario.tags));
            }
        }
        for rule in &feature.rules {
            for scenario in &rule.scenarios {
                if partition.matches_tags(&scenario.tags) {
                    selected.insert(scenario_id(&scenario.tags));
                }
            }
        }
    }

    assert_eq!(&selected, partition.scenario_ids());
    assert_eq!(
        selected,
        BTreeSet::from(
            [
                "runtime-physics-frame-partition-001",
                "runtime-physics-gravity-001",
                "runtime-play-reset-001",
                "runtime-play-smoke-001",
            ]
            .map(str::to_owned)
        )
    );
}

#[test]
fn checked_in_metadata_matches_the_exact_qualification_lock() {
    let features = load_features(default_features_path()).unwrap();
    let metadata = validate_feature_metadata(&features).unwrap();
    assert_metadata_lock(&metadata).unwrap();

    let mut mutations = Vec::new();
    let mut changed = metadata.clone();
    changed[0].feature = "Relabeled feature".to_owned();
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].scenario = "Relabeled scenario".to_owned();
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].scenario_id = "relabelled-scenario-001".to_owned();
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
    changed[0].execution_class = ExecutionClass::Wallclock;
    mutations.push(changed);
    let mut changed = metadata.clone();
    changed[0].source_line += 1;
    mutations.push(changed);
    let mut changed = metadata;
    changed[0].source_path.set_file_name("relabeled.feature");
    mutations.push(changed);

    for mutation in mutations {
        assert!(
            assert_metadata_lock(&mutation).is_err(),
            "every formal metadata relabel must break the checked-in lock"
        );
    }
}

#[test]
fn pre_run_feature_identity_detects_same_metadata_same_line_step_mutation() {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let directory = std::env::temp_dir().join(format!(
        "acacia-feature-identity-{}-{sequence}",
        std::process::id()
    ));
    fs::create_dir(&directory).unwrap();
    let path = directory.join("identity.feature");
    let original = "Feature: Identity\n\n  @scenario:feature-identity-001 \
                    @requirement:runtime.feature.identity @criticality:required \
                    @oracle:state-transition @independence:independently-derived \
                    @environment:headless @deterministic\n  \
                    Scenario: Feature identity\n    Given a stable setup\n    \
                    When the identity snapshot is captured\n    Then the original body\n";
    fs::write(&path, original).unwrap();
    let before = load_features(&path).unwrap();
    let before_metadata = validate_feature_metadata(&before).unwrap();
    let identity = identify_feature_files(&before).unwrap();

    fs::write(
        &path,
        original.replace("the original body", "the mutated body"),
    )
    .unwrap();
    let after = load_features(&path).unwrap();
    let after_metadata = validate_feature_metadata(&after).unwrap();
    assert_eq!(
        before_metadata, after_metadata,
        "the mutation control must preserve formal tags and source lines"
    );
    let error = revalidate_feature_files(&identity)
        .expect_err("step-body mutation must invalidate the pre-run feature identity");
    assert!(error.contains("changed after its pre-run identity was captured"));

    fs::remove_file(path).unwrap();
    fs::remove_dir(directory).unwrap();
}

fn scenario_id(tags: &[String]) -> String {
    tags.iter()
        .find_map(|tag| tag.strip_prefix("scenario:"))
        .expect("validated scenarios have exactly one scenario ID")
        .to_owned()
}

fn assert_metadata_lock(metadata: &[ScenarioMetadata]) -> Result<(), String> {
    let expected = [
        "physics.feature\t4\tDeterministic physics\tA falling body integrates gravity\truntime-physics-gravity-001\truntime.physics.deterministic-gravity\trequired\tproperty\tindependently-derived\theadless\tdeterministic",
        "physics.feature\t18\tDeterministic physics\tPartitioning an equal frame count does not change the simulated body state\truntime-physics-frame-partition-001\truntime.physics.frame-partition-determinism\trequired\tmetamorphic\tindependently-derived\theadless\tdeterministic",
        "smoke.feature\t4\tPlay-mode smoke\tThe core sample loads into play mode and yields a live world\truntime-play-smoke-001\truntime.play-mode.snapshot\trequired\tstate-transition\tindependently-derived\theadless\tdeterministic",
        "physics.feature\t11\tDeterministic physics\tRe-entering play mode discards state mutated by the prior run\truntime-play-reset-001\truntime.play-mode.authored-state-reset\trequired\tstate-transition\tindependently-derived\theadless\tdeterministic",
    ];
    let mut actual = metadata.iter().map(metadata_record).collect::<Vec<_>>();
    actual.sort();
    let mut expected = expected.map(str::to_owned).to_vec();
    expected.sort();
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "checked-in acceptance metadata differs from lock: expected={expected:?}, actual={actual:?}"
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
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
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
        metadata.environment.as_str(),
        metadata.execution_class.tag(),
    )
}
