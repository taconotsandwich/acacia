use std::{collections::BTreeSet, path::PathBuf, sync::OnceLock};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, GherkinScenarioBinding, GherkinScenarioId, MutationId,
    NegativeControl, NegativeControlId, OracleClass, OracleId, OracleIndependence,
    RequirementCriticality, RequirementId,
};

use super::{
    ScenarioCatalog, ScenarioCatalogEntry, ScenarioEvidencePolicy, ScenarioInputAuthority,
    ScenarioNegativeControlBinding, ScenarioReviewStatus,
};
use crate::{
    FixtureSourceKind,
    contract::{
        AcceptanceEnvironment, AutomationMode, ClockControl, FixedTimestep, PlatformTarget,
        RandomnessControl, ScenarioAdapter, ScenarioCapability,
    },
    evidence::{
        ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationId,
        ObservationRequirement, ObservationSetContract, ObservationUnit, ObservationValue,
    },
};

mod build_platform;
mod editor;
mod managed_gpu;
mod managed_sdk;
mod navigation;
mod nostd_host;
mod runtime_core;
mod runtime_io;
mod rust_facade;

#[must_use]
pub fn checked_in_scenario_catalog() -> &'static ScenarioCatalog {
    static CATALOG: OnceLock<ScenarioCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut entries = Vec::new();
        entries.extend(runtime_core::entries());
        entries.extend(navigation::entries());
        entries.extend(runtime_io::entries());
        entries.extend(editor::entries());
        entries.extend(managed_gpu::entries());
        entries.extend(managed_sdk::entries());
        entries.extend(build_platform::entries());
        entries.extend(nostd_host::entries());
        entries.extend(rust_facade::entries());
        assert_eq!(
            entries.len(),
            57,
            "the closed Gherkin catalog has exactly 57 scenario definitions"
        );
        ScenarioCatalog::new(entries).expect("checked-in acceptance scenario catalog is valid")
    })
}

pub(super) struct ScenarioSpec<'a> {
    pub scenario: &'static str,
    pub requirement: &'static str,
    pub criticality: RequirementCriticality,
    pub oracle_class: OracleClass,
    pub independence: OracleIndependence,
    pub clock: ClockSpec,
    pub environment: AcceptanceEnvironment,
    pub platform_target: Option<PlatformTarget>,
    pub adapters: &'a [ScenarioAdapter],
    pub capabilities: &'a [ScenarioCapability],
    pub observations: &'a [ObservationSpec],
    pub controls: &'a [ControlSpec],
}

#[derive(Clone, Copy)]
pub(super) enum ClockSpec {
    None,
    Fixed60,
    Wall,
}

#[derive(Clone, Copy)]
pub(super) struct ObservationSpec {
    pub id: &'static str,
    pub unit: ObservationUnit,
    pub expected: ExpectedSpec,
}

#[derive(Clone, Copy)]
pub(super) enum ExpectedSpec {
    Text(&'static str),
    U64(u64),
    I64(i64),
}

#[derive(Clone, Copy)]
pub(super) struct ControlSpec {
    pub id: &'static str,
    pub mutation_id: &'static str,
    pub observation_id: &'static str,
    pub mutation: &'static str,
    pub expected_detection: &'static str,
}

pub(super) fn entry(spec: ScenarioSpec<'_>) -> ScenarioCatalogEntry {
    let reviewed_source = reviewed_source(spec.scenario);
    let scenario_id =
        GherkinScenarioId::parse(spec.scenario).expect("checked-in scenario ID is valid");
    let requirement_id =
        RequirementId::parse(spec.requirement).expect("checked-in requirement ID is valid");
    let evidence_id = EvidenceDefinitionId::parse(format!("acceptance.{}", spec.scenario))
        .expect("checked-in evidence ID is valid");
    let oracle_id = OracleId::parse(spec.scenario).expect("checked-in oracle ID is valid");
    let contracts = spec
        .observations
        .iter()
        .map(|observation| observation_contract(spec.scenario, *observation))
        .collect::<Vec<_>>();
    let oracle_observation_ids = spec
        .observations
        .iter()
        .map(|observation| {
            ObservationId::parse(observation.id).expect("checked-in observation ID is valid")
        })
        .collect::<Vec<_>>();
    let controls = spec
        .controls
        .iter()
        .map(|control| control_binding(&oracle_id, *control))
        .collect::<Vec<_>>();
    let evidence_policy = ScenarioEvidencePolicy::new(
        evidence_id.clone(),
        oracle_id,
        oracle_observation_ids,
        ObservationSetContract::new(contracts).expect("checked-in observation contract is valid"),
        controls,
    )
    .expect("checked-in evidence policy is valid");
    ScenarioCatalogEntry {
        binding: GherkinScenarioBinding::new(scenario_id, requirement_id, evidence_id),
        criticality: spec.criticality,
        oracle_class: spec.oracle_class,
        oracle_independence: spec.independence,
        automation: AutomationMode::Automated,
        clock: match spec.clock {
            ClockSpec::None => ClockControl::None,
            ClockSpec::Fixed60 => ClockControl::Fixed(
                FixedTimestep::parse("1/60").expect("checked-in timestep is canonical"),
            ),
            ClockSpec::Wall => ClockControl::Wall,
        },
        randomness: RandomnessControl::None,
        environment: spec.environment,
        platform_target: spec.platform_target,
        adapters: spec.adapters.iter().copied().collect::<BTreeSet<_>>(),
        capabilities: spec.capabilities.iter().copied().collect::<BTreeSet<_>>(),
        input_authority: reviewed_input(spec.scenario),
        evidence_policy,
        review_status: ScenarioReviewStatus::Approved,
        reviewed_source_path: Some(PathBuf::from(reviewed_source.path)),
        reviewed_source_digest: Some(EvidenceDigest::from_bytes(reviewed_source.bytes)),
    }
}

fn reviewed_input(scenario: &str) -> ScenarioInputAuthority {
    match scenario {
        "runtime-play-smoke-001" | "runtime-play-lifecycle-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Shared, "sample-core")
        }
        "runtime-play-reset-001" | "runtime-physics-frame-partition-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Local, "falling_body")
        }
        "runtime-physics-zero-gravity-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Local, "zero_gravity_body")
        }
        "runtime-persistence-semantic-save-001"
        | "runtime-persistence-semantic-load-001"
        | "runtime-persistence-corrupt-rollback-001"
        | "runtime-persistence-unsupported-schema-rollback-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Local, "persistence_state")
        }
        "editor-authoring-action-001"
        | "editor-history-undo-redo-001"
        | "editor-save-reopen-001"
        | "editor-ndjson-parity-001"
        | "editor-malformed-route-rollback-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Local, "editor_authoring")
        }
        "editor-hierarchy-multiple-roots-001" | "editor-hierarchy-invalid-dimension-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Local, "c9_hierarchy_ui")
        }
        "import-supported-gltf-001"
        | "import-rejected-input-001"
        | "import-settings-reimport-001"
        | "import-noop-reimport-001" => {
            ScenarioInputAuthority::directory(FixtureSourceKind::Local, "c9_import_workflows")
        }
        "managed-abi-marker-001" | "managed-lifecycle-001" | "managed-field-boundary-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Local, "managed_runtime")
        }
        "build-invalid-request-001"
        | "build-host-invalid-request-001"
        | "build-android-staging-001"
        | "build-web-export-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Local, "c11_platform_build")
        }
        "package-diamond-resolution-001" | "package-cycle-rejection-001" => {
            ScenarioInputAuthority::project(FixtureSourceKind::Local, "c11_package_registry")
        }
        "rust-facade-core-001"
        | "rust-facade-default-001"
        | "rust-facade-dimension-001"
        | "rust-facade-prerequisites-001"
        | "rust-facade-surface-001"
        | "rust-facade-dual-dimension-001" => {
            ScenarioInputAuthority::directory(FixtureSourceKind::Local, "rust_facade")
        }
        "managed-sdk-project-pin-001"
        | "managed-sdk-provision-001"
        | "managed-sdk-rejection-001"
        | "managed-sdk-rust-inert-001" => {
            ScenarioInputAuthority::directory(FixtureSourceKind::Local, "managed_sdk")
        }
        _ => ScenarioInputAuthority::constructed(),
    }
}

struct ReviewedSource {
    path: &'static str,
    bytes: &'static [u8],
}

macro_rules! reviewed_feature {
    ($file:literal) => {
        ReviewedSource {
            path: concat!("crates/acacia-acceptance/tests/features/", $file),
            bytes: include_bytes!(concat!("../../../tests/features/", $file)),
        }
    };
}

fn reviewed_source(scenario: &str) -> ReviewedSource {
    match scenario {
        "runtime-play-smoke-001" | "runtime-play-reset-001" | "runtime-play-lifecycle-001" => {
            reviewed_feature!("runtime_play.feature")
        }
        "runtime-physics-frame-partition-001" | "runtime-physics-zero-gravity-001" => {
            reviewed_feature!("runtime_physics.feature")
        }
        "asset-sync-async-parity-001"
        | "asset-reload-loader-selection-001"
        | "asset-failed-reload-preservation-001" => reviewed_feature!("asset_lifecycle.feature"),
        "runtime-native-script-lifecycle-001"
        | "runtime-unroutable-script-001"
        | "runtime-native-attachment-retry-001" => reviewed_feature!("native_scripting.feature"),
        "runtime-persistence-semantic-save-001"
        | "runtime-persistence-semantic-load-001"
        | "runtime-persistence-corrupt-rollback-001"
        | "runtime-persistence-unsupported-schema-rollback-001" => {
            reviewed_feature!("persistence.feature")
        }
        "runtime-network-loopback-replication-001" => {
            reviewed_feature!("network_replication.feature")
        }
        "runtime-navigation-sub-unit-costs-001" => reviewed_feature!("navigation.feature"),
        "runtime-input-frame-routing-001"
        | "runtime-input-malformed-rollback-001"
        | "runtime-ui-semantic-hit-testing-001" => reviewed_feature!("input_ui.feature"),
        "editor-authoring-action-001"
        | "editor-history-undo-redo-001"
        | "editor-save-reopen-001"
        | "editor-ndjson-parity-001"
        | "editor-malformed-route-rollback-001" => reviewed_feature!("editor_session.feature"),
        "editor-hierarchy-multiple-roots-001" | "editor-hierarchy-invalid-dimension-001" => {
            reviewed_feature!("editor_hierarchy.feature")
        }
        "import-supported-gltf-001"
        | "import-rejected-input-001"
        | "import-settings-reimport-001"
        | "import-noop-reimport-001" => reviewed_feature!("import_workflows.feature"),
        "managed-abi-marker-001" | "managed-lifecycle-001" | "managed-field-boundary-001" => {
            reviewed_feature!("managed_runtime.feature")
        }
        "gpu-quadrant-readback-001" | "gpu-resize-integrity-001" => {
            reviewed_feature!("gpu_readback.feature")
        }
        "build-invalid-request-001"
        | "build-host-invalid-request-001"
        | "build-android-staging-001"
        | "build-web-export-001" => {
            reviewed_feature!("build_platform.feature")
        }
        "build-nostd-desktop-001" | "build-nostd-bare-001" => {
            reviewed_feature!("nostd_host.feature")
        }
        "package-diamond-resolution-001" | "package-cycle-rejection-001" => {
            reviewed_feature!("package_resolution.feature")
        }
        "platform-windows-runtime-launch-001"
        | "platform-ios-runtime-launch-001"
        | "platform-android-runtime-launch-001" => reviewed_feature!("platform_runtime.feature"),
        "rust-facade-core-001"
        | "rust-facade-default-001"
        | "rust-facade-dimension-001"
        | "rust-facade-prerequisites-001"
        | "rust-facade-surface-001"
        | "rust-facade-dual-dimension-001" => reviewed_feature!("rust_facade.feature"),
        "managed-sdk-project-pin-001"
        | "managed-sdk-provision-001"
        | "managed-sdk-rejection-001"
        | "managed-sdk-rust-inert-001" => reviewed_feature!("managed_sdk.feature"),
        _ => panic!("checked-in scenario `{scenario}` has no reviewed feature source"),
    }
}

fn observation_contract(scenario: &str, spec: ObservationSpec) -> ObservationContract {
    let value = match spec.expected {
        ExpectedSpec::Text(value) => ObservationValue::Text(value.to_owned()),
        ExpectedSpec::U64(value) => ObservationValue::U64(value),
        ExpectedSpec::I64(value) => ObservationValue::I64(value),
    };
    let authority_value = match spec.expected {
        ExpectedSpec::Text(value) => format!("text:{value}"),
        ExpectedSpec::U64(value) => format!("u64:{value}"),
        ExpectedSpec::I64(value) => format!("i64:{value}"),
    };
    ObservationContract::new(
        ObservationId::parse(spec.id).expect("checked-in observation ID is valid"),
        ObservationRequirement::Required,
        spec.unit,
        ObservationExpectation::Exact(value),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
            format!(
                "acacia-reviewed-policy-literal\0{scenario}\0{}\0{authority_value}",
                spec.id
            )
            .as_bytes(),
        )),
    )
    .expect("checked-in observation contract is valid")
}

fn control_binding(oracle_id: &OracleId, spec: ControlSpec) -> ScenarioNegativeControlBinding {
    ScenarioNegativeControlBinding::new(
        NegativeControl {
            id: NegativeControlId::parse(spec.id).expect("checked-in negative-control ID is valid"),
            oracle_id: oracle_id.clone(),
            mutation_id: MutationId::parse(spec.mutation_id)
                .expect("checked-in mutation ID is valid"),
            mutation: spec.mutation.to_owned(),
            expected_detection: spec.expected_detection.to_owned(),
        },
        ObservationId::parse(spec.observation_id)
            .expect("checked-in control observation ID is valid"),
    )
}

pub(super) const fn text(id: &'static str, expected: &'static str) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Unitless,
        expected: ExpectedSpec::Text(expected),
    }
}

pub(super) const fn count(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Count,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn unsigned(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Unitless,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn bytes(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Bytes,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn frames(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Frames,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn integer(id: &'static str, expected: i64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Unitless,
        expected: ExpectedSpec::I64(expected),
    }
}

pub(super) const fn pixels(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::Pixels,
        expected: ExpectedSpec::U64(expected),
    }
}

pub(super) const fn world_units(id: &'static str, expected: u64) -> ObservationSpec {
    ObservationSpec {
        id,
        unit: ObservationUnit::WorldUnits,
        expected: ExpectedSpec::U64(expected),
    }
}

#[cfg(test)]
#[path = "../../tests/contract/catalog/checked_in/mod.rs"]
mod tests;
