use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality};

use super::{ClockSpec, ScenarioSpec, entry, text};
use crate::{AcceptanceEnvironment, ScenarioAdapter};

pub(super) fn entries() -> Vec<super::ScenarioCatalogEntry> {
    vec![entry(ScenarioSpec {
        scenario: "runtime-navigation-sub-unit-costs-001",
        requirement: "runtime.navigation.sub-unit-area-costs",
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::ReferenceModel,
        independence: OracleIndependence::IndependentlyDerived,
        clock: ClockSpec::None,
        environment: AcceptanceEnvironment::Headless,
        platform_target: None,
        adapters: &[ScenarioAdapter::NavigationQuery],
        capabilities: &[],
        observations: &[
            text(
                "path.route",
                "equals the independently reconstructed Dijkstra route",
            ),
            text(
                "path.traversal-cost",
                "equals the independently accumulated centroid-distance times destination-area-cost minimum",
            ),
        ],
        controls: &[],
    })]
}
