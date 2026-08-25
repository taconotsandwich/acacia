use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality};

use super::{count, entry, text, ClockSpec, ScenarioSpec};
use crate::{AcceptanceEnvironment, ScenarioAdapter, ScenarioCapability};

pub(super) fn entries() -> Vec<super::ScenarioCatalogEntry> {
    vec![
        entry(ScenarioSpec {
            scenario: "build-nostd-desktop-001",
            requirement: "build.nostd.desktop-packaging",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::CliProcess],
            capabilities: &[
                ScenarioCapability::CompleteDescendantContainment,
                ScenarioCapability::NativeFfi,
            ],
            observations: &[
                text(
                    "linked-tree.projection",
                    "exactly acacia-runtime and data/content.image",
                ),
                count("executable.exit-code", 0),
                count("host-graph.std-runtime-count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "build-nostd-bare-001",
            requirement: "build.nostd.bare-packaging",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::CliProcess],
            capabilities: &[
                ScenarioCapability::CompleteDescendantContainment,
                ScenarioCapability::BareToolchain,
            ],
            observations: &[
                text(
                    "linked-tree.projection",
                    "exactly acacia-runtime-linkcheck, acacia_host.h, data/content.image, and libacacia_host.a",
                ),
                text(
                    "staticlib.exports",
                    "the reviewed acacia_host_init, acacia_host_tick, acacia_host_shutdown, acacia_host_exit_code, and _acacia_scripts symbols",
                ),
            ],
            controls: &[],
        }),
    ]
}
