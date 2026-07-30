use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality};

use super::{count, entry, integer, text, ClockSpec, ControlSpec, ScenarioSpec};
use crate::{AcceptanceEnvironment, ScenarioAdapter, ScenarioCapability};

pub(super) fn entries() -> Vec<super::ScenarioCatalogEntry> {
    vec![
        entry(ScenarioSpec {
            scenario: "runtime-native-script-lifecycle-001",
            requirement: "runtime.scripting.native-lifecycle",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::Fixed60,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::RuntimePlay],
            capabilities: &[
                ScenarioCapability::NativeFfi,
                ScenarioCapability::CompleteDescendantContainment,
            ],
            observations: &[
                text(
                    "native.trace",
                    "Attach, Update(1), Update(2), Destroy",
                ),
                count("scripted-entity.count", 0),
                count("native-script-failure.count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-unroutable-script-001",
            requirement: "runtime.scripting.unroutable-diagnostic",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::Fixed60,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::RuntimePlay],
            capabilities: &[],
            observations: &[
                count("diagnostic.count", 1),
                text("diagnostic.script-name", "Game.Renamed"),
                integer("sentinel.value", 3),
                count("authored-script-field.count", 1),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-native-attachment-retry-001",
            requirement: "runtime.scripting.attachment-retry",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::Fixed60,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::RuntimePlay],
            capabilities: &[
                ScenarioCapability::NativeFfi,
                ScenarioCapability::CompleteDescendantContainment,
            ],
            observations: &[
                count("attachment-failure.count", 1),
                text("attachment-failure.kind", "ColumnNotRegistered"),
                count("attached-instance.count", 1),
                count("attached-instance.update-count", 1),
                text(
                    "pending-state.transition",
                    "present after first failure, consumed only after second-attempt success",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-persistence-semantic-save-001",
            requirement: "runtime.persistence.semantic-save",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ExternalConformance,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::Wall,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::PersistenceStore],
            capabilities: &[],
            observations: &[
                text(
                    "save.container",
                    "ACSV format=1 schema=1 with timestamp inside the captured save-call wall-clock bounds",
                ),
                text(
                    "save.typed-fields",
                    "level=forest-temple; score=4200; health=87; inventory=[bronze-key,healing-herb,moon-shard]",
                ),
                text(
                    "save.metadata",
                    "character=Aria; checkpoint=forest-gate",
                ),
                text(
                    "live-state.projection-digest",
                    "equals the recorded pre-save live-state projection digest",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-persistence-semantic-load-001",
            requirement: "runtime.persistence.semantic-load",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::PersistenceStore],
            capabilities: &[],
            observations: &[text(
                "live-state.typed-projection",
                "level=forest-temple; score=4200; health=87; inventory=[bronze-key,healing-herb,moon-shard]",
            )],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-persistence-corrupt-rollback-001",
            requirement: "runtime.persistence.corrupt-rollback",
            criticality: RequirementCriticality::Critical,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::PersistenceStore],
            capabilities: &[],
            observations: &[
                text("load.error-class", "PersistenceError::InvalidData"),
                text(
                    "live-state.projection-digest",
                    "equals the recorded pre-load live-state projection digest",
                ),
                text("save-slot.digest", "equals recorded corrupt payload digest D"),
            ],
            controls: &[
                ControlSpec {
                    id: "control.persistence-corrupt-rollback.accepts-malformed-slot",
                    mutation_id:
                        "mutation.persistence-corrupt-rollback.accepts-malformed-slot",
                    observation_id: "load.error-class",
                    mutation: "replace the typed invalid-data outcome with an accepted malformed-slot outcome",
                    expected_detection:
                        "the shared rollback qualifier rejects the non-InvalidData outcome",
                },
                ControlSpec {
                    id: "control.persistence-corrupt-rollback.commits-live-state",
                    mutation_id: "mutation.persistence-corrupt-rollback.commits-live-state",
                    observation_id: "live-state.projection-digest",
                    mutation:
                        "replace the post-load live projection and digest with the reviewed loaded state",
                    expected_detection:
                        "the shared rollback qualifier rejects the changed live projection",
                },
                ControlSpec {
                    id: "control.persistence-corrupt-rollback.rewrites-slot",
                    mutation_id: "mutation.persistence-corrupt-rollback.rewrites-slot",
                    observation_id: "save-slot.digest",
                    mutation:
                        "replace the post-load slot length and digest with different valid save bytes",
                    expected_detection:
                        "the shared rollback qualifier rejects the changed slot projection",
                },
            ],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-persistence-unsupported-schema-rollback-001",
            requirement: "runtime.persistence.unsupported-schema-rollback",
            criticality: RequirementCriticality::Critical,
            oracle_class: OracleClass::ExternalConformance,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::PersistenceStore],
            capabilities: &[],
            observations: &[
                text(
                    "load.error-class",
                    "typed unsupported-schema error with actual schema version 2",
                ),
                text(
                    "live-state.projection-digest",
                    "equals the recorded pre-load live-state projection digest",
                ),
                text(
                    "save-slot.digest",
                    "equals recorded schema-2 container digest D",
                ),
            ],
            controls: &[
                ControlSpec {
                    id: "control.persistence-unsupported-schema-rollback.accepts-schema-two",
                    mutation_id:
                        "mutation.persistence-unsupported-schema-rollback.accepts-schema-two",
                    observation_id: "load.error-class",
                    mutation:
                        "replace the typed schema-2 rejection with an accepted load outcome",
                    expected_detection:
                        "the shared rollback qualifier rejects the accepted schema-2 outcome",
                },
                ControlSpec {
                    id: "control.persistence-unsupported-schema-rollback.commits-live-state",
                    mutation_id:
                        "mutation.persistence-unsupported-schema-rollback.commits-live-state",
                    observation_id: "live-state.projection-digest",
                    mutation:
                        "replace the post-load live projection and digest with the reviewed loaded state",
                    expected_detection:
                        "the shared rollback qualifier rejects the changed live projection",
                },
                ControlSpec {
                    id: "control.persistence-unsupported-schema-rollback.rewrites-slot",
                    mutation_id:
                        "mutation.persistence-unsupported-schema-rollback.rewrites-slot",
                    observation_id: "save-slot.digest",
                    mutation:
                        "replace the post-load slot length and digest with schema-1 save bytes",
                    expected_detection:
                        "the shared rollback qualifier rejects the changed slot projection",
                },
            ],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-network-loopback-replication-001",
            requirement: "runtime.network.loopback-replication",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Network,
            platform_target: None,
            adapters: &[ScenarioAdapter::RuntimePlay, ScenarioAdapter::Loopback],
            capabilities: &[],
            observations: &[
                count("client.entity-mapping-count", 1),
                text("client.health", "current=50; maximum=100"),
                count("client.unrelated-applied-message-count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-input-frame-routing-001",
            requirement: "runtime.input.frame-routing",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::Fixed60,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::InputFrame],
            capabilities: &[],
            observations: &[
                text(
                    "jump.phase-sequence",
                    "frame1=Waiting, frame2=Started, frame3=Performed, frame4=Canceled, frame5=Waiting",
                ),
                text(
                    "jump.event-sequence",
                    "frames=[2,3,4] with exact reviewed Started, Performed, and Canceled values",
                ),
                text(
                    "unrelated.phase-sequence",
                    "Waiting on frames 1,2,3,4,5",
                ),
                count("unrelated.event-count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-input-malformed-rollback-001",
            requirement: "runtime.input.malformed-rollback",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::Fixed60,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::InputFrame],
            capabilities: &[],
            observations: &[
                text(
                    "input.error-class",
                    "typed malformed-input error for HandJoint schema-hash mismatch",
                ),
                text(
                    "input.projection-digest",
                    "devices, actions, pending events, frame number, and snapshot history equal the recorded pre-submit projection",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "runtime-ui-semantic-hit-testing-001",
            requirement: "runtime.ui.semantic-hit-testing",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::SemanticUi],
            capabilities: &[],
            observations: &[
                text(
                    "dispatch.case-map",
                    "ancestor-clipping=>background activation count 1; z-order=>high activation count 1; disabled-state=>enabled peer activation count 1; focus-routing=>first text A and second text B",
                ),
                text(
                    "ineligible.case-map",
                    "ancestor-clipping=>overflowing child activation count 0; z-order=>low activation count 0; disabled-state=>disabled activation and focus counts 0; focus-routing=>cross-routed text count 0",
                ),
            ],
            controls: &[],
        }),
    ]
}
