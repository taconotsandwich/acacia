use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality};

use super::{count, entry, text, ClockSpec, ControlSpec, ScenarioSpec};
use crate::{AcceptanceEnvironment, ScenarioAdapter};

const ADAPTERS: &[ScenarioAdapter] = &[ScenarioAdapter::CliProcess];

pub(super) fn entries() -> Vec<super::ScenarioCatalogEntry> {
    vec![
        entry(ScenarioSpec {
            scenario: "managed-sdk-project-pin-001",
            requirement: "managed.sdk.project-pin",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text(
                    "package.sdk-pin",
                    "the C# package global.json selects SDK 10.0.403 with rollForward disable and stable-only resolution",
                ),
                count("distribution-request.count", 0),
                count("published-installation.count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "managed-sdk-provision-001",
            requirement: "managed.sdk.acacia-owned-provisioning",
            criticality: RequirementCriticality::Critical,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                count("distribution-request.count", 1),
                count("published-installation.count", 1),
                text(
                    "managed-host.executable",
                    "both managed builds invoke the same canonical executable in the published SDK root",
                ),
                text(
                    "managed-host.dotnet-root",
                    "both managed builds set DOTNET_ROOT to the canonical published SDK root",
                ),
                count("poison-invocation.count", 0),
            ],
            controls: &[ControlSpec {
                id: "control.managed-sdk-provision.uses-poison-host",
                mutation_id: "mutation.managed-sdk-provision.uses-poison-host",
                observation_id: "managed-host.executable",
                mutation: "replace the private cached executable with the poison PATH dotnet",
                expected_detection:
                    "the executable projection rejects a host outside the published SDK root",
            }],
        }),
        entry(ScenarioSpec {
            scenario: "managed-sdk-rejection-001",
            requirement: "managed.sdk.untrusted-archive-rejection",
            criticality: RequirementCriticality::Critical,
            oracle_class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text(
                    "provisioning.rejection",
                    "the reviewed untrusted SDK input is rejected by its typed provisioner boundary",
                ),
                count("published-installation.count", 0),
                count("escape-entry.count", 0),
                count("partial-staging-artifact.count", 0),
                count("poison-invocation.count", 0),
            ],
            controls: &[ControlSpec {
                id: "control.managed-sdk-rejection.publishes-untrusted-archive",
                mutation_id: "mutation.managed-sdk-rejection.publishes-untrusted-archive",
                observation_id: "provisioning.rejection",
                mutation: "replace the typed archive rejection with a published install",
                expected_detection:
                    "the rejection oracle rejects an accepted untrusted SDK archive",
            }],
        }),
        entry(ScenarioSpec {
            scenario: "managed-sdk-rust-inert-001",
            requirement: "managed.sdk.rust-project-inert",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text(
                    "rust-project.sdk-pin",
                    "the Rust-only project has no global.json SDK pin",
                ),
                count("distribution-request.count", 0),
                count("published-installation.count", 0),
            ],
            controls: &[],
        }),
    ]
}
