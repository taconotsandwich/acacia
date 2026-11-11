use std::{collections::BTreeSet, fs, path::PathBuf};

use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality, RequirementId};
use cucumber::{
    World,
    gherkin::{Feature, GherkinEnv},
    given, then, when,
};

use super::*;

const VALID_TAGS: &str = "@scenario:runtime-play-smoke-001 \
    @requirement:runtime.play-mode.snapshot \
    @criticality:advisory \
    @oracle:structural-inspection \
    @independence:implementation-coupled \
    @automation:automated \
    @timestep:1/60 \
    @randomness:none \
    @environment:headless \
    @adapter:runtime-play";
const VALID_STEPS: &str = "    Given a setup step\n    When an action\n    Then observed";

#[derive(Debug, Default, World)]
struct RegistryWorld;

#[given(regex = "^a .* step$")]
fn broad_step(_: &mut RegistryWorld) {}

#[given("a registered step")]
fn exact_step(_: &mut RegistryWorld) {}

#[when("an action")]
fn action(_: &mut RegistryWorld) {}

#[then("observed")]
fn observed(_: &mut RegistryWorld) {}

fn parse(tags: &str, steps: &str) -> Feature {
    let mut feature = Feature::parse(
        format!("Feature: Contract fixture\n\n  {tags}\n  Scenario: Contract scenario\n{steps}\n"),
        GherkinEnv::default(),
    )
    .expect("synthetic feature must parse");
    feature.path = Some(PathBuf::from("contract-fixture.feature"));
    feature
}

fn valid_feature() -> Feature {
    parse(VALID_TAGS, VALID_STEPS)
}

#[test]
fn valid_metadata_is_fully_typed() {
    let metadata = validate_feature_metadata(&[valid_feature()])
        .expect("complete closed-catalog metadata must pass");
    let scenario = &metadata[0];
    assert_eq!(
        scenario.source_path,
        PathBuf::from("contract-fixture.feature")
    );
    assert_eq!(scenario.source_line, 4);
    assert_eq!(scenario.scenario_id.as_str(), "runtime-play-smoke-001");
    assert!(scenario.cases.is_empty());
    assert_eq!(scenario.execution_ids().len(), 1);
    assert_eq!(scenario.execution_ids()[0].case_id(), None);
    assert_eq!(
        scenario.requirement_id,
        RequirementId::parse("runtime.play-mode.snapshot").unwrap()
    );
    assert_eq!(scenario.criticality, RequirementCriticality::Advisory);
    assert_eq!(scenario.oracle_class, OracleClass::StructuralInspection);
    assert_eq!(
        scenario.oracle_independence,
        OracleIndependence::ImplementationCoupled
    );
    assert_eq!(scenario.automation, AutomationMode::Automated);
    assert_eq!(
        scenario.clock,
        ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap())
    );
    assert_eq!(scenario.randomness, RandomnessControl::None);
    assert_eq!(scenario.environment, AcceptanceEnvironment::Headless);
    assert_eq!(scenario.platform_target, None);
    assert_eq!(
        scenario.adapters,
        BTreeSet::from([ScenarioAdapter::RuntimePlay])
    );
    assert!(scenario.capabilities.is_empty());
}

#[test]
fn required_singleton_dimensions_fail_closed() {
    for missing in [
        "@scenario:runtime-play-smoke-001",
        "@requirement:runtime.play-mode.snapshot",
        "@criticality:advisory",
        "@oracle:structural-inspection",
        "@independence:implementation-coupled",
        "@automation:automated",
        "@timestep:1/60",
        "@randomness:none",
        "@environment:headless",
        "@adapter:runtime-play",
    ] {
        let tags = VALID_TAGS.replace(missing, "");
        let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
            .expect_err("a missing required dimension must fail");
        assert!(
            error.to_string().contains("missing")
                || error.to_string().contains("exactly one")
                || error.to_string().contains("requires"),
            "unexpected error for {missing}: {error}"
        );
    }
}

#[test]
fn tags_outside_the_runner_set_are_unknown() {
    let tags = format!("{VALID_TAGS} @smoke");
    let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
        .expect_err("a tag the runner does not read must be refused")
        .to_string();
    assert!(error.contains("unknown tag `@smoke`"), "{error}");
    let mut feature = valid_feature();
    feature.tags.push("smoke".to_owned());
    let error = validate_feature_schema(&[feature]).unwrap_err().to_string();
    assert!(error.contains("feature: unknown tag `@smoke`"), "{error}");
}

#[test]
fn orthogonal_clock_and_randomness_dimensions_are_exact() {
    for extra in [
        "@clock:none",
        "@clock:wall",
        "@timestep:1/30",
        "@seed:7",
        "@randomness:random",
    ] {
        let tags = format!("{VALID_TAGS} {extra}");
        assert!(validate_feature_schema(&[parse(&tags, VALID_STEPS)]).is_err());
    }
    for malformed in [
        VALID_TAGS.replace("@timestep:1/60", "@timestep:2/120"),
        VALID_TAGS.replace("@timestep:1/60", "@timestep:0/1"),
        VALID_TAGS.replace("@randomness:none", "@seed:07"),
        VALID_TAGS.replace("@randomness:none", "@seed:-1"),
    ] {
        assert!(validate_feature_schema(&[parse(&malformed, VALID_STEPS)]).is_err());
    }
}

#[test]
fn adapters_and_capabilities_are_closed_duplicate_rejecting_sets() {
    for tags in [
        VALID_TAGS.replace("@adapter:runtime-play", ""),
        format!("{VALID_TAGS} @adapter:runtime-play"),
        format!("{VALID_TAGS} @adapter:future"),
        format!("{VALID_TAGS} @capability:gpu @capability:gpu"),
        format!("{VALID_TAGS} @capability:future"),
        format!("{VALID_TAGS} @adapter:"),
        format!("{VALID_TAGS} @capability:"),
    ] {
        assert!(validate_feature_schema(&[parse(&tags, VALID_STEPS)]).is_err());
    }
    let tags = format!(
        "{VALID_TAGS} @adapter:loopback @adapter:asset-server @adapter:gpu-readback \
         @adapter:managed-coreclr @capability:gpu @capability:complete-descendant-containment \
         @capability:native-ffi @capability:dotnet"
    );
    let metadata = validate_feature_schema(&[parse(&tags, VALID_STEPS)]).unwrap();
    assert_eq!(
        metadata[0].adapters,
        BTreeSet::from([
            ScenarioAdapter::RuntimePlay,
            ScenarioAdapter::AssetServer,
            ScenarioAdapter::Loopback,
            ScenarioAdapter::ManagedCoreclr,
            ScenarioAdapter::GpuReadback,
        ])
    );
    assert_eq!(
        metadata[0].capabilities,
        BTreeSet::from([
            ScenarioCapability::Gpu,
            ScenarioCapability::CompleteDescendantContainment,
            ScenarioCapability::NativeFfi,
            ScenarioCapability::Dotnet,
        ])
    );
}

#[test]
fn platform_target_is_closed_and_environment_bound() {
    let headless_target = format!("{VALID_TAGS} @target:windows");
    let error = validate_feature_schema(&[parse(&headless_target, VALID_STEPS)]).unwrap_err();
    assert!(error.to_string().contains("forbidden outside"));

    let unknown = VALID_TAGS
        .replace("@environment:headless", "@environment:platform")
        .replace("@adapter:runtime-play", "@adapter:platform-build")
        + " @target:linux";
    assert!(
        validate_feature_schema(&[parse(&unknown, VALID_STEPS)])
            .unwrap_err()
            .to_string()
            .contains("unknown platform target")
    );

    let missing = VALID_TAGS
        .replace("@environment:headless", "@environment:platform")
        .replace("@adapter:runtime-play", "@adapter:platform-build");
    assert!(
        validate_feature_schema(&[parse(&missing, VALID_STEPS)])
            .unwrap_err()
            .to_string()
            .contains("requires an exact")
    );

    let duplicate = format!("{} @target:android @target:android-arm64", missing);
    assert!(validate_feature_schema(&[parse(&duplicate, VALID_STEPS)]).is_err());

    let valid = format!(
        "{missing} @target:android-arm64 @capability:android-toolchain \
         @capability:complete-descendant-containment"
    );
    let metadata = validate_feature_schema(&[parse(&valid, VALID_STEPS)]).unwrap();
    assert_eq!(
        metadata[0].platform_target,
        Some(PlatformTarget::AndroidArm64)
    );
}

#[test]
fn manual_and_automated_oracles_cannot_impersonate_each_other() {
    let manual_without_human = VALID_TAGS.replace("@automation:automated", "@automation:manual");
    assert!(
        validate_feature_schema(&[parse(&manual_without_human, VALID_STEPS)])
            .unwrap_err()
            .to_string()
            .contains("manual automation requires")
    );

    let automated_human = VALID_TAGS
        .replace("@oracle:structural-inspection", "@oracle:human-review")
        .replace(
            "@independence:implementation-coupled",
            "@independence:independent-human-judgment",
        );
    assert!(
        validate_feature_schema(&[parse(&automated_human, VALID_STEPS)])
            .unwrap_err()
            .to_string()
            .contains("automated execution cannot claim")
    );
}

#[test]
fn execution_partitions_are_automation_and_environment_exact() {
    let headless_id = "partition-headless-001";
    let gpu_id = "partition-gpu-001";
    let manual_id = "partition-manual-001";
    let headless = parse(
        &VALID_TAGS.replace("runtime-play-smoke-001", headless_id),
        VALID_STEPS,
    );
    let gpu_tags = VALID_TAGS
        .replace("runtime-play-smoke-001", gpu_id)
        .replace("@environment:headless", "@environment:gpu");
    let gpu = parse(&gpu_tags, VALID_STEPS);
    let manual_tags = VALID_TAGS
        .replace("runtime-play-smoke-001", manual_id)
        .replace("@automation:automated", "@automation:manual")
        .replace("@oracle:structural-inspection", "@oracle:human-review")
        .replace(
            "@independence:implementation-coupled",
            "@independence:independent-human-judgment",
        );
    let manual = parse(&manual_tags, VALID_STEPS);
    let features = vec![headless, gpu, manual];
    let metadata = validate_feature_schema(&features).unwrap();
    for (target, id, feature) in [
        (
            ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
            headless_id,
            &features[0],
        ),
        (
            ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Gpu),
            gpu_id,
            &features[1],
        ),
        (
            ExecutionTarget::new(AutomationMode::Manual, AcceptanceEnvironment::Headless),
            manual_id,
            &features[2],
        ),
    ] {
        let partition = ExecutionPartition::from_metadata(&metadata, target).unwrap();
        assert_eq!(partition.scenario_ids(), &BTreeSet::from([id.to_owned()]));
        assert!(partition.matches_tags(&feature.scenarios[0].tags));
    }
    let partition = ExecutionPartition::from_metadata(
        &metadata,
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
    )
    .unwrap();
    let mut malformed = features[0].scenarios[0].tags.clone();
    malformed.push("scenario:not-formal".to_owned());
    assert!(!partition.matches_tags(&malformed));
    let mut unknown = features[0].scenarios[0].tags.clone();
    unknown.push("smoke".to_owned());
    assert!(!partition.matches_tags(&unknown));
}

#[test]
fn platform_execution_partitions_are_target_exact() {
    let windows_id = "partition-windows-001";
    let android_id = "partition-android-001";
    let windows_tags = format!(
        "{} @target:windows @capability:target-device \
         @capability:complete-descendant-containment",
        VALID_TAGS
            .replace("runtime-play-smoke-001", windows_id)
            .replace("@environment:headless", "@environment:platform")
            .replace("@adapter:runtime-play", "@adapter:platform-build")
    );
    let android_tags = format!(
        "{} @target:android @capability:target-device \
         @capability:complete-descendant-containment",
        VALID_TAGS
            .replace("runtime-play-smoke-001", android_id)
            .replace("@environment:headless", "@environment:platform")
            .replace("@adapter:runtime-play", "@adapter:platform-build")
    );
    let features = vec![
        parse(&windows_tags, VALID_STEPS),
        parse(&android_tags, VALID_STEPS),
    ];
    let metadata = validate_feature_schema(&features).unwrap();
    let target = ExecutionTarget::for_platform(AutomationMode::Automated, PlatformTarget::Windows);
    let partition = ExecutionPartition::from_metadata(&metadata, target).unwrap();

    assert_eq!(
        partition.scenario_ids(),
        &BTreeSet::from([windows_id.to_owned()])
    );
    assert!(partition.matches_tags(&features[0].scenarios[0].tags));
    assert!(!partition.matches_tags(&features[1].scenarios[0].tags));
}

#[test]
fn runner_capabilities_are_only_explicitly_authored_requirements() {
    let tags = format!(
        "{} @capability:complete-descendant-containment \
         @capability:native-ffi @capability:dotnet",
        VALID_TAGS.replace("@adapter:runtime-play", "@adapter:managed-coreclr")
    );
    let metadata = validate_feature_schema(&[parse(&tags, VALID_STEPS)]).unwrap();
    let partition = ExecutionPartition::from_metadata(
        &metadata,
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
    )
    .unwrap();
    let capabilities = required_runner_capabilities(&metadata, &partition).unwrap();
    assert_eq!(
        capabilities,
        vec![
            RunnerCapability {
                capability: ScenarioCapability::CompleteDescendantContainment,
                environment_variable: COMPLETE_DESCENDANT_CONTAINMENT_CAPABILITY_ENV,
                required_value: "1",
            },
            RunnerCapability {
                capability: ScenarioCapability::NativeFfi,
                environment_variable: NATIVE_FFI_CAPABILITY_ENV,
                required_value: "1",
            },
            RunnerCapability {
                capability: ScenarioCapability::Dotnet,
                environment_variable: DOTNET_CAPABILITY_ENV,
                required_value: "1",
            },
        ]
    );
    let probes = CapabilityProbeRegistry::default();
    let missing = execution::preflight_runner_capability_values(&capabilities, &probes, |_| None);
    assert_eq!(missing.status(), CapabilityPreflightStatus::Unavailable);
    for invalid in ["", "true", "01", " 1", "1 "] {
        let summary = execution::preflight_runner_capability_values(&capabilities, &probes, |_| {
            Some(invalid.into())
        });
        assert_eq!(summary.status(), CapabilityPreflightStatus::Failed);
    }
    let unproven =
        execution::preflight_runner_capability_values(&capabilities, &probes, |_| Some("1".into()));
    assert_eq!(unproven.status(), CapabilityPreflightStatus::Failed);
    assert!(unproven.outcomes().iter().all(|outcome| matches!(
        outcome,
        CapabilityPreflightOutcome::Failed {
            reason: CapabilityPreflightReason::ProbeResultMissing,
            ..
        }
    )));
}

#[test]
fn metadata_must_be_scenario_local_and_ids_unique() {
    let mut inherited = valid_feature();
    inherited.tags = inherited.scenarios[0].tags.clone();
    inherited.scenarios[0].tags.clear();
    assert!(
        validate_feature_schema(&[inherited])
            .unwrap_err()
            .to_string()
            .contains("must be declared on each scenario")
    );

    let first = valid_feature();
    let mut second = valid_feature();
    second.name = "Second feature".to_owned();
    assert!(
        validate_feature_schema(&[first, second])
            .unwrap_err()
            .to_string()
            .contains("duplicate scenario ID")
    );
}

#[test]
fn step_phases_and_registry_matches_fail_closed() {
    let invalid_phases = parse(
        VALID_TAGS,
        "    Given a registered step\n    Then observed\n    When an action",
    );
    assert!(
        validate_feature_schema(&[invalid_phases])
            .unwrap_err()
            .to_string()
            .contains("regresses")
    );

    let feature = parse(
        VALID_TAGS,
        "    Given an undefined step\n    And a registered step\n    Then an outcome",
    );
    let display = validate_step_definitions(&[feature], &RegistryWorld::collection())
        .unwrap_err()
        .to_string();
    assert!(display.contains("undefined Given step"));
    assert!(display.contains("ambiguous Given step"));
    assert!(display.contains("undefined Then step"));
}

#[test]
fn retry_and_skip_escapes_are_forbidden() {
    for tag in ["retry", "retry(2)", "allow-skipped", "ALLOW_SKIPPED:reason"] {
        let mut feature = valid_feature();
        feature.scenarios[0].tags.push(tag.to_owned());
        let error = validate_feature_schema(&[feature]).unwrap_err().to_string();
        assert!(error.contains(&format!("unknown tag `@{tag}`")), "{error}");
    }
}

#[test]
fn criticality_tag_is_schema_valid_and_catalog_governed() {
    let critical = VALID_TAGS.replace("@criticality:advisory", "@criticality:critical");
    validate_feature_schema(&[parse(&critical, VALID_STEPS)]).unwrap();
}

#[test]
fn duplicate_scenario_ids_across_features_are_rejected() {
    let first = valid_feature();
    let mut second = valid_feature();
    second.name = "Second feature".to_owned();
    assert!(
        validate_feature_schema(&[first, second])
            .unwrap_err()
            .to_string()
            .contains("duplicate scenario ID")
    );
}

#[test]
fn allow_skipped_is_forbidden_at_feature_and_scenario_scope() {
    let mut feature = valid_feature();
    feature.tags.push("allow-skipped".to_owned());
    feature.scenarios[0]
        .tags
        .push("ALLOW_SKIPPED:reason".to_owned());
    let display = validate_feature_schema(&[feature]).unwrap_err().to_string();
    assert!(
        display.contains("unknown tag `@allow-skipped`"),
        "{display}"
    );
    assert!(
        display.contains("unknown tag `@ALLOW_SKIPPED:reason`"),
        "{display}"
    );
}

#[test]
fn allow_skipped_is_forbidden_at_rule_and_examples_scope() {
    let mut rule = Feature::parse(
        format!(
            "Feature: Rule fixture\n\n  @allow.skipped.because\n  Rule: Qualified rule\n\n    \
             {VALID_TAGS}\n    Scenario: Contract scenario\n{VALID_STEPS}\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    rule.path = Some(PathBuf::from("rule-fixture.feature"));
    assert!(
        validate_feature_schema(&[rule])
            .unwrap_err()
            .to_string()
            .contains("unknown tag `@allow.skipped.because`")
    );

    let mut examples = Feature::parse(
        format!(
            "Feature: Outline fixture\n\n  {VALID_TAGS}\n  Scenario Outline: Contract scenario\n    \
             Then <outcome>\n\n    @allow_skipped\n    Examples:\n      | case_id | outcome |\n      \
             | first-case | observed |\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    examples.path = Some(PathBuf::from("outline-fixture.feature"));
    assert!(
        validate_feature_schema(&[examples])
            .unwrap_err()
            .to_string()
            .contains("unknown tag `@allow_skipped`")
    );
}

#[test]
fn scenarios_require_ordered_given_when_then_phases() {
    let features = [
        parse(VALID_TAGS, ""),
        parse(VALID_TAGS, "    When an action\n    Then observed"),
        parse(VALID_TAGS, "    Given a registered step\n    Then observed"),
        parse(
            VALID_TAGS,
            "    Given a registered step\n    When an action",
        ),
        parse(
            VALID_TAGS,
            "    Given a registered step\n    Then observed\n    When an action",
        ),
    ];
    let display = validate_feature_schema(&features).unwrap_err().to_string();
    for expected in [
        "no executable steps",
        "no Given setup",
        "no When action",
        "no Then assertion",
        "regresses the Given/When/Then phase order",
    ] {
        assert!(
            display.contains(expected),
            "missing `{expected}` in {display}"
        );
    }
}

#[test]
fn undefined_and_ambiguous_steps_are_rejected_before_execution() {
    let feature = parse(
        VALID_TAGS,
        "    Given an undefined step\n    And a registered step\n    Then an outcome",
    );
    let display = validate_step_definitions(&[feature], &RegistryWorld::collection())
        .unwrap_err()
        .to_string();
    assert!(display.contains("undefined Given step `an undefined step`"));
    assert!(display.contains("ambiguous Given step `a registered step`"));
    assert!(display.contains("undefined Then step `an outcome`"));
}

#[cfg(unix)]
#[test]
fn feature_inventory_rejects_symlinks_and_special_entries() {
    use std::os::unix::{fs::symlink, net::UnixListener};

    let root =
        std::env::temp_dir().join(format!("acacia-contract-inventory-{}", std::process::id()));
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    fs::create_dir(&root).unwrap();
    let feature = root.join("valid.feature");
    fs::write(
        &feature,
        format!("Feature: Inventory\n\n  {VALID_TAGS}\n  Scenario: Valid\n{VALID_STEPS}\n"),
    )
    .unwrap();
    let link = root.join("linked.feature");
    symlink(&feature, &link).unwrap();
    assert!(load_features(&root).unwrap_err().contains("symbolic link"));
    fs::remove_file(link).unwrap();

    let socket = root.join("inventory.socket");
    let listener = UnixListener::bind(&socket).unwrap();
    assert!(
        load_features(&root)
            .unwrap_err()
            .contains("neither a regular file nor a directory")
    );
    drop(listener);
    fs::remove_file(socket).unwrap();
    fs::remove_file(feature).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn empty_and_in_memory_suites_do_not_pass() {
    assert!(
        validate_feature_schema(&[])
            .unwrap_err()
            .to_string()
            .contains("contains no scenarios")
    );
    let mut feature = valid_feature();
    feature.path = None;
    assert!(
        validate_feature_schema(&[feature])
            .unwrap_err()
            .to_string()
            .contains("source path is unavailable")
    );
}
