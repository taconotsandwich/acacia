use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality};

use super::{ClockSpec, ControlSpec, ScenarioSpec, bytes, count, entry, integer, text, unsigned};
use crate::{AcceptanceEnvironment, ScenarioAdapter, ScenarioCapability};

const MANAGED_CAPABILITIES: &[ScenarioCapability] = &[
    ScenarioCapability::NativeFfi,
    ScenarioCapability::Dotnet,
    ScenarioCapability::CompleteDescendantContainment,
];

pub(super) fn entries() -> Vec<super::ScenarioCatalogEntry> {
    vec![
        entry(ScenarioSpec {
            scenario: "managed-abi-marker-001",
            requirement: "managed.runtime.abi-marker",
            criticality: RequirementCriticality::Critical,
            oracle_class: OracleClass::ExternalConformance,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Managed,
            platform_target: None,
            adapters: &[ScenarioAdapter::ManagedCoreclr],
            capabilities: MANAGED_CAPABILITIES,
            observations: &[
                unsigned(
                    "handshake.abi-marker",
                    (acacia_script_cs::hosting::abi::MANAGED_ABI_VERSION
                        | acacia_script_cs::hosting::abi::MANAGED_ABI_EDITOR_CAPABILITY) as u64,
                ),
                text(
                    "session.readiness",
                    "managed-play-loaded=true; script-dispatch-ready=true; data-dispatch-ready=true; play-dispatch-ready=true",
                ),
                text(
                    "assembly.provenance",
                    "role=engine-assembly; resolved path, byte length, and digest equal the pre-setup producer artifact",
                ),
            ],
            controls: &[
                ControlSpec {
                    id: "control.managed-abi-marker.wrong-marker",
                    mutation_id: "mutation.managed-abi-marker.wrong-marker",
                    observation_id: "handshake.abi-marker",
                    mutation: "replace the public managed ABI marker with 0",
                    expected_detection: "reject a managed ABI marker without the required editor capability",
                },
                ControlSpec {
                    id: "control.managed-abi-marker.not-ready",
                    mutation_id: "mutation.managed-abi-marker.not-ready",
                    observation_id: "session.readiness",
                    mutation: "set all managed session readiness fields to false",
                    expected_detection: "reject a managed session that is not fully ready",
                },
                ControlSpec {
                    id: "control.managed-abi-marker.wrong-assembly-provenance",
                    mutation_id: "mutation.managed-abi-marker.wrong-assembly-provenance",
                    observation_id: "assembly.provenance",
                    mutation: "substitute gameplay assembly role, path, and digest for Acacia.Engine",
                    expected_detection: "reject Acacia.Engine provenance that differs from the producer artifact",
                },
            ],
        }),
        entry(ScenarioSpec {
            scenario: "managed-lifecycle-001",
            requirement: "managed.runtime.lifecycle",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::Fixed60,
            environment: AcceptanceEnvironment::Managed,
            platform_target: None,
            adapters: &[ScenarioAdapter::ManagedCoreclr],
            capabilities: MANAGED_CAPABILITIES,
            observations: &[
                text(
                    "lifecycle.trace",
                    "Awake, OnEnable, Start, Update(1), Update(2), OnDisable, OnDestroy",
                ),
                count("attachment.consumed-count", 1),
                text(
                    "teardown.order",
                    "managed session teardown completes before fixture workspace removal",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "managed-field-boundary-001",
            requirement: "managed.runtime.field-boundary",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ExternalConformance,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Managed,
            platform_target: None,
            adapters: &[ScenarioAdapter::ManagedCoreclr],
            capabilities: MANAGED_CAPABILITIES,
            observations: &[
                text("script.type-name", "AcaciaAcceptance.ManagedRuntime.FieldBoundaryProbe"),
                text("script.type-id", "0xff9c537acb73adec"),
                text("layout.fingerprint", "0xcd4a516f8e521c96"),
                bytes("layout.blob-size", 8),
                bytes("layout.blob-alignment", 4),
                text(
                    "layout.fixed-fields",
                    "Health(type-tag=1, offset=0), Speed(type-tag=0, offset=4)",
                ),
                text(
                    "layout.dynamic-fields",
                    "Label(type-tag=13, dynamic-kind=0, element-tag=0, key-tag=0)",
                ),
                integer("values.managed-health", 137),
                integer("values.native-health", 137),
                text("values.managed-speed-bits", "0x40200000"),
                text("values.native-speed-bits", "0x40200000"),
                text("values.managed-label", "reviewed-field"),
                text("values.native-label", "reviewed-field"),
                text(
                    "controls.rejection-trace",
                    "wrong-layout-fingerprint=>registration-commit-quarantined with the healthy subset registered; swapped-field-identities=>registration-commit-quarantined with the healthy subset registered; missing-required-export=>function-not-found before native mutation",
                ),
            ],
            controls: &[],
        }),
    ]
}
