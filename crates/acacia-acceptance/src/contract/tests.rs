use std::collections::BTreeSet;

use acacia_validation::{OracleIndependence, RequirementCriticality};
use cucumber::{
    gherkin::{Feature, GherkinEnv},
    given, then, when, World,
};

use super::*;

const VALID_TAGS: &str = "@scenario:runtime-smoke-001 \
    @requirement:runtime.play-mode.snapshot \
    @criticality:required \
    @oracle:state-transition \
    @independence:independently-derived \
    @environment:headless \
    @deterministic";
const VALID_STEPS: &str =
    "    Given a setup step\n    When an action\n    Then observed";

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
fn valid_metadata_is_typed() {
    let metadata = validate_feature_metadata(&[valid_feature()])
        .expect("complete qualified metadata must pass");
    assert_eq!(metadata.len(), 1);
    assert_eq!(
        metadata[0].source_path,
        PathBuf::from("contract-fixture.feature")
    );
    assert_eq!(metadata[0].source_line, 4);
    assert_eq!(metadata[0].scenario_id, "runtime-smoke-001");
    assert_eq!(
        metadata[0].requirement_id,
        RequirementId::parse("runtime.play-mode.snapshot").unwrap()
    );
    assert_eq!(metadata[0].criticality, RequirementCriticality::Required);
    assert_eq!(metadata[0].oracle_class, OracleClass::StateTransition);
    assert_eq!(
        metadata[0].oracle_independence,
        OracleIndependence::IndependentlyDerived
    );
    assert_eq!(metadata[0].environment, AcceptanceEnvironment::Headless);
    assert_eq!(metadata[0].execution_class, ExecutionClass::Deterministic);
}

#[test]
fn each_metadata_field_is_required() {
    let fields = [
        "@scenario:runtime-smoke-001",
        "@requirement:runtime.play-mode.snapshot",
        "@criticality:required",
        "@oracle:state-transition",
        "@independence:independently-derived",
        "@environment:headless",
    ];
    for missing in fields {
        let tags = format!(
            "{} @deterministic",
            fields
                .into_iter()
                .filter(|field| *field != missing)
                .collect::<Vec<_>>()
                .join(" ")
        );
        let error = validate_feature_metadata(&[parse(&tags, "    Then a registered outcome")])
            .expect_err("a missing metadata field must fail");
        assert!(
            error.to_string().contains("missing"),
            "unexpected error for {missing}: {error}"
        );
    }
}

#[test]
fn duplicate_and_malformed_metadata_is_rejected() {
    let duplicate_fields = [
        "@scenario:runtime-smoke-002",
        "@requirement:runtime.play-mode.second-snapshot",
        "@criticality:advisory",
        "@oracle:property",
        "@independence:implementation-coupled",
        "@environment:editor",
    ];
    for duplicate in duplicate_fields {
        let tags = format!("{VALID_TAGS} {duplicate}");
        let error = validate_feature_metadata(&[parse(&tags, "    Then a registered outcome")])
            .expect_err("duplicate fields must fail");
        assert!(
            error.to_string().contains("duplicate"),
            "unexpected duplicate-field error for {duplicate}: {error}"
        );
    }

    let malformed = [
        "@scenario:Runtime_Smoke",
        "@requirement:runtime",
        "@criticality:mandatory",
        "@oracle:self-confirming",
        "@independence:self-confirming",
        "@environment:anywhere",
        "@deterministic",
    ]
    .join(" ");
    let error = validate_feature_metadata(&[parse(&malformed, "    Then a registered outcome")])
        .expect_err("malformed values must fail");
    let display = error.to_string();
    assert!(display.contains("malformed scenario ID"));
    assert!(display.contains("malformed requirement ID"));
    assert!(display.contains("unknown requirement criticality"));
    assert!(display.contains("unknown oracle class"));
    assert!(display.contains("unknown oracle independence"));
    assert!(display.contains("unknown acceptance environment"));
}

#[test]
fn execution_class_is_required_and_mutually_exclusive() {
    let without_execution = VALID_TAGS.replace(" @deterministic", "");
    let error =
        validate_feature_metadata(&[parse(&without_execution, "    Then a registered outcome")])
            .expect_err("an execution class is required");
    assert!(error.to_string().contains("missing execution class"));

    for (tag, expected) in EXECUTION_TAGS {
        let mut tags = format!("{without_execution} @{tag}");
        if expected == ExecutionClass::Gpu {
            tags = tags.replace("@environment:headless", "@environment:gpu");
        } else if expected == ExecutionClass::Manual {
            tags = tags
                .replace("@oracle:state-transition", "@oracle:human-review")
                .replace(
                    "@independence:independently-derived",
                    "@independence:independent-human-judgment",
                );
        }
        let metadata = validate_feature_metadata(&[parse(&tags, VALID_STEPS)])
            .expect("each canonical execution class must be accepted");
        assert_eq!(metadata[0].execution_class, expected);
    }

    for conflicting in ["@gpu", "@deterministic"] {
        let tags = format!("{VALID_TAGS} {conflicting}");
        let error = validate_feature_metadata(&[parse(&tags, "    Then a registered outcome")])
            .expect_err("duplicate or conflicting execution classes must fail");
        assert!(error
            .to_string()
            .contains("duplicate or conflicting execution classes"));
    }
}

#[test]
fn execution_class_parser_accepts_only_canonical_scope_names() {
    for execution_class in ExecutionClass::ALL {
        assert_eq!(
            execution_class.tag().parse::<ExecutionClass>(),
            Ok(execution_class)
        );
    }
    for invalid in [
        "",
        "@gpu",
        "GPU",
        "wall-clock",
        "automatic",
        " deterministic",
        "manual ",
    ] {
        assert!(
            invalid.parse::<ExecutionClass>().is_err(),
            "`{invalid}` must not select an execution class"
        );
    }
    assert!(ExecutionClass::Deterministic.is_automated());
    assert!(ExecutionClass::Gpu.is_automated());
    assert!(ExecutionClass::Wallclock.is_automated());
    assert!(!ExecutionClass::Manual.is_automated());
}

#[test]
fn manual_and_automated_oracles_cannot_impersonate_each_other() {
    let manual_without_human = VALID_TAGS.replace("@deterministic", "@manual");
    let error = validate_feature_metadata(&[parse(
        &manual_without_human,
        "    Then a registered outcome",
    )])
    .expect_err("manual execution must carry an explicit human oracle");
    assert!(error.to_string().contains(
        "manual execution requires `@oracle:human-review` and \
         `@independence:independent-human-judgment`"
    ));

    let automated_human = VALID_TAGS
        .replace("@oracle:state-transition", "@oracle:human-review")
        .replace(
            "@independence:independently-derived",
            "@independence:independent-human-judgment",
        );
    let error =
        validate_feature_metadata(&[parse(&automated_human, "    Then a registered outcome")])
            .expect_err("automated execution cannot claim human judgment");
    assert!(error
        .to_string()
        .contains("automated execution cannot claim a human-review oracle"));
}

#[test]
fn execution_partitions_are_exact_disjoint_and_fail_closed() {
    let cases = [
        ("partition-deterministic-001", ExecutionClass::Deterministic),
        ("partition-gpu-001", ExecutionClass::Gpu),
        ("partition-wallclock-001", ExecutionClass::Wallclock),
        ("partition-manual-001", ExecutionClass::Manual),
    ];
    let features = cases
        .iter()
        .map(|(scenario_id, execution_class)| {
            let mut tags = VALID_TAGS
                .replace("runtime-smoke-001", scenario_id)
                .replace("@deterministic", &format!("@{}", execution_class.tag()));
            if *execution_class == ExecutionClass::Gpu {
                tags = tags.replace("@environment:headless", "@environment:gpu");
            } else if *execution_class == ExecutionClass::Manual {
                tags = tags
                    .replace("@oracle:state-transition", "@oracle:human-review")
                    .replace(
                        "@independence:independently-derived",
                        "@independence:independent-human-judgment",
                    );
            }
            parse(&tags, VALID_STEPS)
        })
        .collect::<Vec<_>>();
    let metadata =
        validate_feature_metadata(&features).expect("mixed execution metadata must validate");
    let mut all_partition_ids = BTreeSet::new();

    for (scenario_id, execution_class) in cases {
        let partition = ExecutionPartition::from_metadata(&metadata, execution_class)
            .expect("each authored class has a nonempty partition");
        assert_eq!(
            partition.scenario_ids(),
            &BTreeSet::from([scenario_id.to_owned()])
        );
        for id in partition.scenario_ids() {
            assert!(
                all_partition_ids.insert(id.clone()),
                "execution partitions must be disjoint at `{id}`"
            );
        }

        let scenario = metadata
            .iter()
            .find(|scenario| scenario.scenario_id == scenario_id)
            .expect("partition scenario metadata exists");
        let source = features
            .iter()
            .find(|feature| {
                feature.scenarios[0]
                    .tags
                    .iter()
                    .any(|tag| tag == &format!("scenario:{}", scenario.scenario_id))
            })
            .expect("partition scenario source exists");
        assert!(partition.matches_tags(&source.scenarios[0].tags));

        let mut conflicting = source.scenarios[0].tags.clone();
        conflicting.push("deterministic".to_owned());
        assert!(!partition.matches_tags(&conflicting));
        let mut duplicate_id = source.scenarios[0].tags.clone();
        duplicate_id.push("scenario:forged-001".to_owned());
        assert!(!partition.matches_tags(&duplicate_id));
    }

    assert_eq!(
        all_partition_ids,
        cases
            .into_iter()
            .map(|(scenario_id, _)| scenario_id.to_owned())
            .collect()
    );
    assert!(
        ExecutionPartition::from_metadata(&metadata, ExecutionClass::Gpu).is_ok(),
        "the authored GPU partition remains selectable"
    );
    assert!(
        ExecutionPartition::from_metadata(&metadata[..1], ExecutionClass::Gpu)
            .expect_err("an unauthored class must not become a vacuous passing partition")
            .contains("contains no scenarios")
    );
    let mut overlapping = metadata.clone();
    let overlapping_id = overlapping[0].scenario_id.clone();
    overlapping[1].scenario_id = overlapping_id;
    assert!(
        ExecutionPartition::from_metadata(&overlapping, ExecutionClass::Deterministic)
            .expect_err("one scenario ID cannot belong to two execution partitions")
            .contains("duplicate scenario")
    );
}

#[test]
fn duplicate_scenario_ids_across_features_are_rejected() {
    let first = valid_feature();
    let mut second = valid_feature();
    second.name = "Second feature".to_owned();
    let error = validate_feature_metadata(&[first, second])
        .expect_err("scenario IDs must be globally unique");
    assert!(error.to_string().contains("duplicate scenario ID"));
}

#[test]
fn allow_skipped_is_forbidden_at_feature_and_scenario_scope() {
    let mut feature = valid_feature();
    feature.tags.push("allow-skipped".to_owned());
    feature.scenarios[0]
        .tags
        .push("ALLOW_SKIPPED:reason".to_owned());
    let error =
        validate_feature_metadata(&[feature]).expect_err("skip escapes must fail everywhere");
    let display = error.to_string();
    assert!(display.contains("@allow-skipped"));
    assert!(display.contains("@ALLOW_SKIPPED:reason"));
}

#[test]
fn allow_skipped_is_forbidden_at_rule_and_examples_scope() {
    let mut rule = Feature::parse(
        format!(
            "Feature: Rule fixture\n\n  @allow.skipped.because\n  Rule: Qualified rule\n\n    \
             {VALID_TAGS}\n    Scenario: Contract scenario\n      Then an outcome\n"
        ),
        GherkinEnv::default(),
    )
    .expect("synthetic rule must parse");
    rule.path = Some(PathBuf::from("rule-fixture.feature"));
    let error = validate_feature_metadata(&[rule]).expect_err("rule skip escape must fail");
    assert!(error.to_string().contains("@allow.skipped.because"));

    let mut examples = Feature::parse(
        format!(
            "Feature: Outline fixture\n\n  {VALID_TAGS}\n  Scenario Outline: Contract scenario\n    \
             Then <outcome>\n\n    @allow_skipped\n    Examples:\n      | outcome |\n      | observed |\n"
        ),
        GherkinEnv::default(),
    )
    .expect("synthetic outline must parse");
    examples.path = Some(PathBuf::from("outline-fixture.feature"));
    let error = validate_feature_metadata(&[examples]).expect_err("examples skip escape must fail");
    assert!(error.to_string().contains("@allow_skipped"));
}

#[test]
fn metadata_must_be_local_to_each_scenario() {
    let mut feature = valid_feature();
    feature.tags = feature.scenarios[0].tags.clone();
    feature.scenarios[0].tags.clear();
    let error = validate_feature_metadata(&[feature])
        .expect_err("inherited metadata is not scenario-local");
    let display = error.to_string();
    assert!(display.contains("must be declared on each scenario"));
    assert!(display.contains("missing scenario ID"));
    assert!(display.contains("execution class must be declared on each scenario"));
    assert!(display.contains("missing execution class"));
}

#[test]
fn scenarios_require_ordered_given_when_then_phases() {
    let no_steps = parse(VALID_TAGS, "");
    let no_given = parse(
        VALID_TAGS,
        "    When an action\n    Then a registered outcome",
    );
    let no_when = parse(
        VALID_TAGS,
        "    Given a registered step\n    Then a registered outcome",
    );
    let no_then = parse(
        VALID_TAGS,
        "    Given a registered step\n    When an action",
    );
    let regressed = parse(
        VALID_TAGS,
        "    Given a registered step\n    Then a registered outcome\n    When an action",
    );
    let error = validate_feature_metadata(&[no_steps, no_given, no_when, no_then, regressed])
        .expect_err("missing or regressed scenario phases must fail");
    let display = error.to_string();
    assert!(display.contains("no executable steps"));
    assert!(display.contains("no Given setup"));
    assert!(display.contains("no When action"));
    assert!(display.contains("no Then assertion"));
    assert!(display.contains("regresses the Given/When/Then phase order"));
}

#[test]
fn undefined_and_ambiguous_steps_are_rejected_before_execution() {
    let feature = parse(
        VALID_TAGS,
        "    Given an undefined step\n    And a registered step\n    Then an outcome",
    );
    let error = validate_step_definitions(&[feature], &RegistryWorld::collection())
        .expect_err("zero or multiple registry matches must fail");
    let display = error.to_string();
    assert!(display.contains("undefined Given step `an undefined step`"));
    assert!(display.contains("ambiguous Given step `a registered step`"));
    assert!(display.contains("undefined Then step `an outcome`"));
}

#[test]
fn scenario_outlines_are_matched_after_examples_expansion() {
    let feature = Feature::parse(
        format!(
            "Feature: Outline fixture\n\n  {VALID_TAGS}\n  Scenario Outline: Contract scenario\n    \
             Then <outcome>\n\n    Examples:\n      | outcome |\n      | observed |\n"
        ),
        GherkinEnv::default(),
    )
    .expect("synthetic outline must parse");
    validate_step_definitions(&[feature], &RegistryWorld::collection())
        .expect("expanded example value must match the registered step");
}

#[test]
fn scenario_outlines_are_rejected_for_zero_one_and_multiple_rows() {
    let sources = [
        format!(
            "Feature: Outline fixture\n\n  {VALID_TAGS}\n  \
             Scenario Outline: Contract scenario\n    Then observed\n"
        ),
        format!(
            "Feature: Outline fixture\n\n  {VALID_TAGS}\n  \
             Scenario Outline: Contract scenario\n    Then <outcome>\n\n    \
             Examples:\n      | outcome |\n      | observed |\n"
        ),
        format!(
            "Feature: Outline fixture\n\n  {VALID_TAGS}\n  \
             Scenario Outline: Contract scenario\n    Then <outcome>\n\n    \
             Examples:\n      | outcome |\n      | observed |\n      | observed |\n"
        ),
    ];
    for source in sources {
        let mut feature = Feature::parse(source, GherkinEnv::default()).unwrap();
        feature.path = Some(PathBuf::from("outline-fixture.feature"));
        let error = validate_feature_metadata(&[feature])
            .expect_err("every Scenario Outline form must fail closed");
        assert!(error
            .to_string()
            .contains("Scenario Outlines and Examples are unsupported"));
    }
}

#[test]
fn critical_gherkin_is_rejected_before_catalog_construction() {
    let tags = VALID_TAGS.replace("@criticality:required", "@criticality:critical");
    let error = validate_feature_metadata(&[parse(&tags, "    Then an outcome")])
        .expect_err("critical Gherkin cannot claim an unauthored negative control");
    assert!(error
        .to_string()
        .contains("cannot author the required independent negative-control evidence"));
}

#[test]
fn retry_policies_are_forbidden_at_every_gherkin_scope() {
    for retry in ["retry", "retry(2)", "Retry.2", "retry-2", "retry_2"] {
        let mut scenario = valid_feature();
        scenario.scenarios[0].tags.push(retry.to_owned());
        assert!(validate_feature_metadata(&[scenario])
            .unwrap_err()
            .to_string()
            .contains("exactly one evidence-bearing attempt"));
    }

    let mut feature = valid_feature();
    feature.tags.push("retry".to_owned());
    assert!(validate_feature_metadata(&[feature])
        .unwrap_err()
        .to_string()
        .contains("forbidden `@retry`"));

    let mut nested = Feature::parse(
        format!(
            "Feature: Retry scopes\n\n  @retry.2\n  Rule: Retried rule\n\n    \
             {VALID_TAGS}\n    Scenario Outline: Retried outline\n      Then <outcome>\n\n      \
             @retry(3)\n      Examples:\n        | outcome |\n        | observed |\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    nested.path = Some(PathBuf::from("retry-scopes.feature"));
    let display = validate_feature_metadata(&[nested])
        .unwrap_err()
        .to_string();
    assert!(display.contains("@retry.2"));
    assert!(display.contains("@retry(3)"));
}

#[test]
fn automated_environment_policy_is_exact_and_exports_required_capabilities() {
    for environment in ["editor", "network", "platform"] {
        let tags = VALID_TAGS.replace(
            "@environment:headless",
            &format!("@environment:{environment}"),
        );
        let error = validate_feature_metadata(&[parse(&tags, "    Then an outcome")])
            .expect_err("unsupported automated environments must fail preflight");
        assert!(error
            .to_string()
            .contains("under the current runner capability policy"));
    }

    let gpu_headless = VALID_TAGS.replace("@deterministic", "@gpu");
    assert!(validate_feature_metadata(&[parse(&gpu_headless, "    Then an outcome")]).is_err());
    let deterministic_gpu = VALID_TAGS.replace("@environment:headless", "@environment:gpu");
    assert!(
        validate_feature_metadata(&[parse(&deterministic_gpu, "    Then an outcome")]).is_err()
    );

    let gpu = VALID_TAGS
        .replace("@deterministic", "@gpu")
        .replace("@environment:headless", "@environment:gpu");
    let gpu_metadata = validate_feature_metadata(&[parse(&gpu, VALID_STEPS)]).unwrap();
    assert_eq!(
        required_runner_capabilities(&gpu_metadata, ExecutionClass::Gpu).unwrap(),
        vec![RunnerCapability {
            environment_variable: GPU_CAPABILITY_ENV,
            required_value: "1",
        }]
    );

    let managed = VALID_TAGS.replace("@environment:headless", "@environment:managed");
    let managed_metadata = validate_feature_metadata(&[parse(&managed, VALID_STEPS)]).unwrap();
    let capabilities =
        required_runner_capabilities(&managed_metadata, ExecutionClass::Deterministic).unwrap();
    assert_eq!(
        capabilities,
        vec![RunnerCapability {
            environment_variable: NATIVE_FFI_CAPABILITY_ENV,
            required_value: "1",
        }]
    );
    for invalid in [None, Some(""), Some("true"), Some("01"), Some(" 1")] {
        let error = execution::validate_runner_capability_values(&capabilities, |_| {
            invalid.map(std::ffi::OsString::from)
        })
        .expect_err("only the exact capability value `1` may authorize execution");
        assert!(error.contains("must equal `1`"));
    }
    execution::validate_runner_capability_values(&capabilities, |_| Some("1".into())).unwrap();
    assert!(required_runner_capabilities(&managed_metadata, ExecutionClass::Manual).is_err());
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
        format!("Feature: Inventory\n\n  {VALID_TAGS}\n  Scenario: Valid\n    Then observed\n"),
    )
    .unwrap();
    let link = root.join("linked.feature");
    symlink(&feature, &link).unwrap();
    assert!(load_features(&root).unwrap_err().contains("symbolic link"));
    fs::remove_file(link).unwrap();

    let socket = root.join("inventory.socket");
    let listener = UnixListener::bind(&socket).unwrap();
    assert!(load_features(&root)
        .unwrap_err()
        .contains("neither a regular file nor a directory"));
    drop(listener);
    fs::remove_file(socket).unwrap();
    fs::remove_file(feature).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn an_empty_suite_is_not_a_passing_suite() {
    let error =
        validate_feature_metadata(&[]).expect_err("zero scenarios must not pass validation");
    assert!(error.to_string().contains("contains no scenarios"));
}

#[test]
fn in_memory_scenarios_cannot_claim_file_provenance() {
    let mut feature = valid_feature();
    feature.path = None;

    let error = validate_feature_metadata(&[feature])
        .expect_err("a scenario without a parsed source path must fail");

    assert!(error.to_string().contains("source path is unavailable"));
}
