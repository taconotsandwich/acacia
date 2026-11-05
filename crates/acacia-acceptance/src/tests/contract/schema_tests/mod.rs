use std::{collections::BTreeSet, path::PathBuf};

use cucumber::gherkin::{Feature, GherkinEnv};

use super::*;

const VALID_TAGS: &str = "@scenario:runtime-play-smoke-001 \
    @requirement:runtime.play-mode.snapshot \
    @criticality:required \
    @oracle:state-transition \
    @independence:independently-derived \
    @automation:automated \
    @timestep:1/60 \
    @randomness:none \
    @environment:headless \
    @adapter:runtime-play";
const VALID_STEPS: &str = "    Given an immutable setup\n    When one product action occurs\n    Then a public result is observed";

fn parse(tags: &str) -> Feature {
    parse_with_steps(tags, VALID_STEPS)
}

fn parse_with_steps(tags: &str, steps: &str) -> Feature {
    let mut feature = Feature::parse(
        format!("Feature: Schema fixture\n\n  {tags}\n  Scenario: Schema scenario\n{steps}\n"),
        GherkinEnv::default(),
    )
    .unwrap();
    feature.path = Some(PathBuf::from("schema-fixture.feature"));
    feature
}

fn without_tag(tag: &str) -> FeatureContractError {
    let tags = VALID_TAGS
        .split_whitespace()
        .filter(|candidate| *candidate != tag)
        .collect::<Vec<_>>()
        .join(" ");
    validate_feature_schema(&[parse(&tags)]).unwrap_err()
}

#[test]
fn identity_and_oracle_fields_are_required() {
    for (tag, expected) in [
        (
            "@requirement:runtime.play-mode.snapshot",
            "missing requirement ID tag",
        ),
        (
            "@criticality:required",
            "missing requirement criticality tag",
        ),
        ("@oracle:state-transition", "missing oracle class tag"),
        (
            "@independence:independently-derived",
            "missing oracle independence tag",
        ),
        ("@automation:automated", "missing automation tag"),
        ("@environment:headless", "missing environment tag"),
    ] {
        assert!(
            without_tag(tag)
                .violations()
                .iter()
                .any(|violation| violation.contains(expected)),
            "missing `{expected}` for {tag}"
        );
    }
}

#[test]
fn catalog_rejects_unknown_and_mismatched_requirements() {
    let unknown = VALID_TAGS.replace(
        "@requirement:runtime.play-mode.snapshot",
        "@requirement:runtime.play-mode.invented",
    );
    assert!(
        validate_feature_metadata(&[parse(&unknown)])
            .unwrap_err()
            .to_string()
            .contains("unknown requirement ID")
    );

    let mismatch = VALID_TAGS.replace(
        "@requirement:runtime.play-mode.snapshot",
        "@requirement:runtime.physics.zero-gravity-invariant",
    );
    assert!(
        validate_feature_metadata(&[parse(&mismatch)])
            .unwrap_err()
            .to_string()
            .contains("catalog-bound to requirement")
    );
}

#[test]
fn duplicate_and_malformed_singletons_are_rejected() {
    for duplicate in [
        "@scenario:runtime-smoke-002",
        "@requirement:runtime.play-mode.second-snapshot",
        "@criticality:advisory",
        "@oracle:property",
        "@independence:implementation-coupled",
        "@automation:manual",
        "@environment:editor",
    ] {
        let tags = format!("{VALID_TAGS} {duplicate}");
        assert!(
            validate_feature_schema(&[parse(&tags)])
                .unwrap_err()
                .to_string()
                .contains("duplicate"),
            "duplicate {duplicate} was not rejected"
        );
    }

    let malformed = "@scenario:Runtime_Smoke @requirement:runtime \
        @criticality:mandatory @oracle:self-confirming \
        @independence:self-confirming @automation:automatic \
        @clock:later @randomness:random @environment:anywhere @adapter:future";
    let display = validate_feature_schema(&[parse(malformed)])
        .unwrap_err()
        .to_string();
    for expected in [
        "must be lowercase kebab-case",
        "malformed requirement ID",
        "unknown requirement criticality",
        "unknown oracle class",
        "unknown oracle independence",
        "unknown automation",
        "unknown clock control",
        "unknown randomness control",
        "unknown acceptance environment",
        "unknown adapter",
    ] {
        assert!(
            display.contains(expected),
            "missing `{expected}` in {display}"
        );
    }
}

#[test]
fn clock_and_randomness_values_are_typed_and_canonical() {
    let seeded = VALID_TAGS
        .replace("@randomness:none", "@seed:7")
        .replace("@timestep:1/60", "@clock:wall");
    let metadata = validate_feature_schema(&[parse(&seeded)]).unwrap();
    assert_eq!(metadata[0].clock, ClockControl::Wall);
    assert_eq!(metadata[0].randomness, RandomnessControl::Seed(7));

    for (replacement, expected) in [
        ("@timestep:1/0", "must both be nonzero"),
        ("@timestep:2/120", "must be reduced"),
        ("@seed:07", "canonical decimal"),
    ] {
        let tags = if replacement.starts_with("@seed:") {
            VALID_TAGS.replace("@randomness:none", replacement)
        } else {
            VALID_TAGS.replace("@timestep:1/60", replacement)
        };
        assert!(
            validate_feature_schema(&[parse(&tags)])
                .unwrap_err()
                .to_string()
                .contains(expected),
            "missing `{expected}` for {replacement}"
        );
    }
}

#[test]
fn all_closed_platform_targets_parse_exactly() {
    for target in ["android-arm64", "web-wasm32", "windows", "ios", "android"] {
        let capability = match target {
            "android-arm64" => {
                " @capability:android-toolchain @capability:complete-descendant-containment"
            }
            "web-wasm32" => {
                " @capability:web-toolchain @capability:complete-descendant-containment"
            }
            "windows" | "ios" | "android" => " @capability:complete-descendant-containment",
            _ => unreachable!("closed target table"),
        };
        let tags = format!(
            "{} @target:{target}{capability}",
            VALID_TAGS
                .replace("@environment:headless", "@environment:platform")
                .replace("@adapter:runtime-play", "@adapter:platform-build")
        );
        assert_eq!(
            validate_feature_schema(&[parse(&tags)]).unwrap()[0]
                .platform_target
                .unwrap()
                .as_str(),
            target
        );
    }
}

#[test]
fn all_primary_environments_and_capabilities_parse_exactly() {
    for (name, expected) in [
        ("headless", AcceptanceEnvironment::Headless),
        ("editor", AcceptanceEnvironment::Editor),
        ("gpu", AcceptanceEnvironment::Gpu),
        ("managed", AcceptanceEnvironment::Managed),
        ("network", AcceptanceEnvironment::Network),
    ] {
        let tags = VALID_TAGS.replace("@environment:headless", &format!("@environment:{name}"));
        assert_eq!(
            validate_feature_schema(&[parse(&tags)]).unwrap()[0].environment,
            expected
        );
        assert_eq!(expected.as_str(), name);
    }
    let platform = format!(
        "{} @target:windows",
        VALID_TAGS.replace("@environment:headless", "@environment:platform")
    );
    assert_eq!(
        validate_feature_schema(&[parse(&platform)]).unwrap()[0].environment,
        AcceptanceEnvironment::Platform
    );

    for (adapter, names, expected, target) in [
        (
            "editor-session",
            &["unix-editor-host"][..],
            BTreeSet::from([ScenarioCapability::UnixEditorHost]),
            None,
        ),
        (
            "gpu-readback",
            &["gpu", "complete-descendant-containment"][..],
            BTreeSet::from([
                ScenarioCapability::Gpu,
                ScenarioCapability::CompleteDescendantContainment,
            ]),
            None,
        ),
        (
            "managed-coreclr",
            &["complete-descendant-containment", "native-ffi", "dotnet"][..],
            BTreeSet::from([
                ScenarioCapability::NativeFfi,
                ScenarioCapability::Dotnet,
                ScenarioCapability::CompleteDescendantContainment,
            ]),
            None,
        ),
        (
            "managed-nativeaot",
            &["complete-descendant-containment", "native-ffi", "nativeaot"][..],
            BTreeSet::from([
                ScenarioCapability::NativeFfi,
                ScenarioCapability::Nativeaot,
                ScenarioCapability::CompleteDescendantContainment,
            ]),
            None,
        ),
        (
            "platform-build",
            &["complete-descendant-containment", "android-toolchain"][..],
            BTreeSet::from([
                ScenarioCapability::AndroidToolchain,
                ScenarioCapability::CompleteDescendantContainment,
            ]),
            Some("android-arm64"),
        ),
        (
            "platform-build",
            &["complete-descendant-containment", "web-toolchain"][..],
            BTreeSet::from([
                ScenarioCapability::WebToolchain,
                ScenarioCapability::CompleteDescendantContainment,
            ]),
            Some("web-wasm32"),
        ),
        (
            "cli-process",
            &["complete-descendant-containment", "bare-toolchain"][..],
            BTreeSet::from([
                ScenarioCapability::CompleteDescendantContainment,
                ScenarioCapability::BareToolchain,
            ]),
            None,
        ),
        (
            "platform-build",
            &["complete-descendant-containment", "target-device"][..],
            BTreeSet::from([
                ScenarioCapability::TargetDevice,
                ScenarioCapability::CompleteDescendantContainment,
            ]),
            Some("windows"),
        ),
    ] {
        let capability_tags = names
            .iter()
            .map(|name| format!("@capability:{name}"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut tags = format!(
            "{} {capability_tags}",
            VALID_TAGS.replace("@adapter:runtime-play", &format!("@adapter:{adapter}"))
        );
        if let Some(target) = target {
            tags = format!(
                "{} @target:{target}",
                tags.replace("@environment:headless", "@environment:platform")
            );
        }
        let metadata = validate_feature_schema(&[parse(&tags)]).unwrap();
        assert_eq!(metadata[0].capabilities, expected);
        for (name, capability) in names.iter().zip(expected) {
            assert_eq!(capability.as_str(), *name);
        }
    }
}

#[test]
fn clock_none_is_a_positive_non_simulation_control() {
    let tags = VALID_TAGS
        .replace("@timestep:1/60", "@clock:none")
        .replace("@adapter:runtime-play", "@adapter:asset-server");
    let metadata = validate_feature_schema(&[parse(&tags)]).unwrap();
    assert_eq!(metadata[0].clock, ClockControl::None);
    assert_eq!(
        metadata[0].adapters,
        BTreeSet::from([ScenarioAdapter::AssetServer])
    );
}

#[test]
fn platform_capabilities_reject_mismatched_targets() {
    for (capability, target, expected) in [
        ("android-toolchain", "windows", "`@target:android-arm64`"),
        ("web-toolchain", "android-arm64", "`@target:web-wasm32`"),
        ("target-device", "web-wasm32", "`@target:windows`"),
    ] {
        let tags = format!(
            "{} @target:{target} @capability:{capability}",
            VALID_TAGS
                .replace("@environment:headless", "@environment:platform")
                .replace("@adapter:runtime-play", "@adapter:platform-build")
        );
        let error = validate_feature_schema(&[parse(&tags)]).unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "missing `{expected}` in {error}"
        );
    }
}

#[test]
fn public_boundary_adapters_are_distinct_canonical_schema_values() {
    for (name, expected) in [
        ("runtime-play", ScenarioAdapter::RuntimePlay),
        ("navigation-query", ScenarioAdapter::NavigationQuery),
        ("persistence-store", ScenarioAdapter::PersistenceStore),
        ("input-frame", ScenarioAdapter::InputFrame),
        ("semantic-ui", ScenarioAdapter::SemanticUi),
        ("asset-server", ScenarioAdapter::AssetServer),
        ("editor-session", ScenarioAdapter::EditorSession),
        (
            "editor-ndjson-process",
            ScenarioAdapter::EditorNdjsonProcess,
        ),
        ("editor-ui", ScenarioAdapter::EditorUi),
        ("import-process", ScenarioAdapter::ImportProcess),
        ("cargo-process", ScenarioAdapter::CargoProcess),
        ("cli-process", ScenarioAdapter::CliProcess),
        ("loopback", ScenarioAdapter::Loopback),
        ("managed-coreclr", ScenarioAdapter::ManagedCoreclr),
        ("managed-nativeaot", ScenarioAdapter::ManagedNativeaot),
        ("gpu-readback", ScenarioAdapter::GpuReadback),
        ("platform-build", ScenarioAdapter::PlatformBuild),
    ] {
        let mut tags = VALID_TAGS.replace("@adapter:runtime-play", &format!("@adapter:{name}"));
        match expected {
            ScenarioAdapter::EditorSession | ScenarioAdapter::EditorUi => {
                tags.push_str(" @capability:unix-editor-host");
            }
            ScenarioAdapter::EditorNdjsonProcess => {
                tags.push_str(
                    " @capability:unix-editor-host \
                     @capability:complete-descendant-containment",
                );
            }
            ScenarioAdapter::ImportProcess => {
                tags.push_str(" @capability:complete-descendant-containment");
            }
            ScenarioAdapter::GpuReadback => {
                tags.push_str(" @capability:gpu @capability:complete-descendant-containment");
            }
            ScenarioAdapter::ManagedCoreclr => {
                tags.push_str(
                    " @capability:native-ffi @capability:dotnet \
                     @capability:complete-descendant-containment",
                );
            }
            ScenarioAdapter::ManagedNativeaot => {
                tags.push_str(
                    " @capability:native-ffi @capability:nativeaot \
                     @capability:complete-descendant-containment",
                );
            }
            ScenarioAdapter::PlatformBuild => {
                tags = format!(
                    "{} @target:android-arm64 @capability:android-toolchain \
                     @capability:complete-descendant-containment",
                    tags.replace("@environment:headless", "@environment:platform")
                );
            }
            ScenarioAdapter::RuntimePlay
            | ScenarioAdapter::NavigationQuery
            | ScenarioAdapter::PersistenceStore
            | ScenarioAdapter::InputFrame
            | ScenarioAdapter::SemanticUi
            | ScenarioAdapter::AssetServer
            | ScenarioAdapter::CargoProcess
            | ScenarioAdapter::CliProcess
            | ScenarioAdapter::Loopback => {}
        }
        let metadata = validate_feature_schema(&[parse(&tags)]).unwrap();
        assert_eq!(metadata[0].adapters, BTreeSet::from([expected]));
        assert_eq!(expected.as_str(), name);
    }
}

#[test]
fn scenario_without_requirement_tag_is_rejected() {
    assert!(
        without_tag("@requirement:runtime.play-mode.snapshot")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing requirement ID tag"))
    );
}

#[test]
fn unknown_requirement_tag_is_rejected() {
    let tags = VALID_TAGS.replace(
        "@requirement:runtime.play-mode.snapshot",
        "@requirement:runtime.play-mode.invented",
    );
    assert!(
        validate_feature_metadata(&[parse(&tags)])
            .unwrap_err()
            .to_string()
            .contains("unknown requirement ID `runtime.play-mode.invented`")
    );
}

#[test]
fn known_but_mismatched_requirement_tag_is_rejected() {
    let tags = VALID_TAGS.replace(
        "@requirement:runtime.play-mode.snapshot",
        "@requirement:runtime.physics.zero-gravity-invariant",
    );
    assert!(
        validate_feature_metadata(&[parse(&tags)])
            .unwrap_err()
            .to_string()
            .contains("catalog-bound to requirement")
    );
}

#[test]
fn duplicate_scenario_id_is_rejected() {
    let first = parse(VALID_TAGS);
    let mut second = parse(VALID_TAGS);
    second.path = Some(PathBuf::from("second-schema-fixture.feature"));
    assert!(
        validate_feature_schema(&[first, second])
            .unwrap_err()
            .to_string()
            .contains("duplicate scenario ID")
    );
}

#[test]
fn scenario_without_criticality_tag_is_rejected() {
    assert!(
        without_tag("@criticality:required")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing requirement criticality tag"))
    );
}

#[test]
fn scenario_without_oracle_tag_is_rejected() {
    assert!(
        without_tag("@oracle:state-transition")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing oracle class tag"))
    );
}

#[test]
fn scenario_without_oracle_independence_tag_is_rejected() {
    assert!(
        without_tag("@independence:independently-derived")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing oracle independence tag"))
    );
}

#[test]
fn scenario_without_environment_tag_is_rejected() {
    assert!(
        without_tag("@environment:headless")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing environment tag"))
    );
}

#[test]
fn scenario_without_automation_tag_is_rejected() {
    assert!(
        without_tag("@automation:automated")
            .violations()
            .iter()
            .any(|violation| violation.contains("missing automation tag"))
    );
}

#[test]
fn scenario_without_clock_control_is_rejected() {
    assert!(
        without_tag("@timestep:1/60")
            .violations()
            .iter()
            .any(|violation| violation.contains("declare exactly one clock control"))
    );
}

#[test]
fn scenario_without_randomness_control_is_rejected() {
    assert!(
        without_tag("@randomness:none")
            .violations()
            .iter()
            .any(|violation| violation.contains("declare exactly one randomness control"))
    );
}

#[test]
fn duplicate_clock_controls_are_rejected() {
    for tag in ["@clock:none", "@clock:wall", "@timestep:1/30"] {
        let error = validate_feature_schema(&[parse(&format!("{VALID_TAGS} {tag}"))]).unwrap_err();
        assert!(
            error.to_string().contains("exactly one clock control"),
            "unexpected error for {tag}: {error}"
        );
    }
}

#[test]
fn conflicting_randomness_controls_are_rejected() {
    let error = validate_feature_schema(&[parse(&format!("{VALID_TAGS} @seed:7"))]).unwrap_err();
    assert!(error.to_string().contains("exactly one randomness control"));
}

#[test]
fn noncanonical_seed_is_rejected() {
    let tags = VALID_TAGS.replace("@randomness:none", "@seed:07");
    assert!(
        validate_feature_schema(&[parse(&tags)])
            .unwrap_err()
            .to_string()
            .contains("canonical decimal")
    );
}

#[test]
fn malformed_timestep_is_rejected() {
    for (value, expected) in [
        ("0/60", "must both be nonzero"),
        ("01/60", "canonical decimal"),
        ("2/120", "must be reduced"),
        ("0.0166667", "positive reduced rational"),
    ] {
        let tags = VALID_TAGS.replace("@timestep:1/60", &format!("@timestep:{value}"));
        let error = validate_feature_schema(&[parse(&tags)]).unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "missing `{expected}` for {value}: {error}"
        );
    }
}

#[test]
fn scenario_outline_requires_unique_case_ids() {
    let cases = [
        (
            "    Examples:\n      | value |\n      | first |\n",
            "exactly one `case_id` column",
        ),
        (
            "    Examples:\n      | case_id | value |\n      |         | first |\n",
            "malformed Scenario Outline case_id",
        ),
        (
            "    Examples:\n      | case_id | value |\n      | repeated | first |\n      | repeated | second |\n",
            "duplicate Scenario Outline case_id `repeated`",
        ),
        (
            "    Examples:\n      | case_id | value | value |\n      | first-case | first | second |\n",
            "duplicate Examples header `value` in columns 2 and 3",
        ),
    ];
    for (examples, expected) in cases {
        let mut feature = Feature::parse(
            format!(
                "Feature: Outline schema\n\n  {VALID_TAGS}\n  Scenario Outline: Cases\n    \
                 Given an immutable setup\n    When <value> occurs\n    Then a result is observed\n\n\
                 {examples}"
            ),
            GherkinEnv::default(),
        )
        .unwrap();
        feature.path = Some(PathBuf::from("outline-schema.feature"));
        let error = validate_feature_schema(&[feature]).unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "missing `{expected}` in {error}"
        );
    }
}

#[test]
fn scenario_without_then_is_rejected() {
    let feature = parse_with_steps(
        VALID_TAGS,
        "    Given an immutable setup\n    When one product action occurs",
    );
    assert!(
        validate_feature_schema(&[feature])
            .unwrap_err()
            .to_string()
            .contains("no Then assertion")
    );
}

#[test]
fn scenario_id_requires_numeric_ordinal_suffix() {
    let tags = VALID_TAGS.replace(
        "@scenario:runtime-play-smoke-001",
        "@scenario:runtime-play-smoke",
    );
    assert!(
        validate_feature_schema(&[parse(&tags)])
            .unwrap_err()
            .to_string()
            .contains("numeric ordinal suffix")
    );
}
