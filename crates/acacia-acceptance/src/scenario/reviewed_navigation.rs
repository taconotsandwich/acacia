pub(in crate::scenario) mod oracle;

use std::collections::BTreeSet;

use oracle::{
    NavigationObservation, observe_public_query, qualify_reviewed_graph, reviewed_two_route_mesh,
};

use crate::{
    AcceptanceWorld, ObservationId, ObservationUnit, ObservationValue, ObservedObservation,
};

const ROUTE_EXPECTATION: &str = "equals the independently reconstructed Dijkstra route";
const COST_EXPECTATION: &str =
    "equals the independently accumulated centroid-distance times destination-area-cost minimum";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedNavigationAssertion {
    Route,
    TraversalCost,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedNavigationDriver {
    prepared: bool,
    observation: Option<NavigationObservation>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_navigation(&mut self) -> Result<(), String> {
        if self.reviewed_navigation.prepared {
            return Err("reviewed navigation Given executed more than once".to_owned());
        }
        if self.scope.plan().scenario_id().as_str() != "runtime-navigation-sub-unit-costs-001" {
            return Err(format!(
                "reviewed navigation binding does not own scenario `{}`",
                self.scope.plan().scenario_id()
            ));
        }
        let mesh = reviewed_two_route_mesh();
        qualify_reviewed_graph(&mesh)?;
        self.scope.install_constructed_workspace()?;
        self.scope.navigation_query()?.mount_mesh(mesh)?;
        self.reviewed_navigation.prepared = true;
        Ok(())
    }

    pub fn execute_reviewed_navigation_query(&mut self) -> Result<(), String> {
        if !self.reviewed_navigation.prepared {
            return Err("reviewed navigation When ran before Given".to_owned());
        }
        if self.reviewed_navigation.observation.is_some() {
            return Err("reviewed navigation When executed more than once".to_owned());
        }
        let observation = self
            .scope
            .navigation_query()?
            .with_query(observe_public_query)??;
        self.reviewed_navigation.observation = Some(observation);
        Ok(())
    }

    pub fn record_reviewed_navigation(
        &mut self,
        assertion: ReviewedNavigationAssertion,
    ) -> Result<(), String> {
        let observation = self
            .reviewed_navigation
            .observation
            .as_ref()
            .ok_or_else(|| "reviewed navigation Then ran before When".to_owned())?;
        let (id, expected, matches, actual) = match assertion {
            ReviewedNavigationAssertion::Route => (
                "path.route",
                ROUTE_EXPECTATION,
                observation.route_matches(),
                observation.route_actual(),
            ),
            ReviewedNavigationAssertion::TraversalCost => (
                "path.traversal-cost",
                COST_EXPECTATION,
                observation.cost_matches(),
                observation.cost_actual(),
            ),
        };
        if !self.reviewed_navigation.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed navigation observation `{id}` was recorded more than once"
            ));
        }
        self.scope.record_observation(ObservedObservation::new(
            ObservationId::parse(id).map_err(|error| error.to_string())?,
            ObservationUnit::Unitless,
            ObservationValue::Text(if matches { expected.to_owned() } else { actual }),
        ))
    }
}
