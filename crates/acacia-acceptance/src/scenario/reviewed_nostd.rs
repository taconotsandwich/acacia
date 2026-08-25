mod process;

use std::collections::BTreeSet;

use crate::{AcceptanceWorld, ObservationId, ObservedObservation};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::scenario) enum ReviewedNostdScenario {
    Desktop,
    Bare,
}

impl ReviewedNostdScenario {
    fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        match world.scope.plan().scenario_id().as_str() {
            "build-nostd-desktop-001" => Ok(Self::Desktop),
            "build-nostd-bare-001" => Ok(Self::Bare),
            other => Err(format!(
                "reviewed no-std binding does not own scenario `{other}`"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedNostdAssertion {
    DesktopTree,
    DesktopExit,
    DesktopGraph,
    BareTree,
    BareExports,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedNostdDriver {
    scenario: Option<ReviewedNostdScenario>,
    observation: Option<process::NostdObservation>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_nostd(&mut self) -> Result<(), String> {
        if self.reviewed_nostd.scenario.is_some() {
            return Err("reviewed no-std Given executed more than once".to_owned());
        }
        let scenario = ReviewedNostdScenario::from_world(self)?;
        self.scope.install_constructed_workspace()?;
        process::scaffold(&mut self.scope, scenario)?;
        self.reviewed_nostd.scenario = Some(scenario);
        Ok(())
    }

    pub fn execute_reviewed_nostd(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_nostd
            .scenario
            .ok_or_else(|| "reviewed no-std When ran before Given".to_owned())?;
        if self.reviewed_nostd.observation.is_some() {
            return Err("reviewed no-std When executed more than once".to_owned());
        }
        self.reviewed_nostd.observation = Some(process::execute(&mut self.scope, scenario)?);
        Ok(())
    }

    pub fn record_reviewed_nostd(
        &mut self,
        assertion: ReviewedNostdAssertion,
    ) -> Result<(), String> {
        let scenario = self
            .reviewed_nostd
            .scenario
            .ok_or_else(|| "reviewed no-std Then ran before Given".to_owned())?;
        let observation = self
            .reviewed_nostd
            .observation
            .as_ref()
            .ok_or_else(|| "reviewed no-std Then ran before When".to_owned())?;
        let values = observation.project(scenario, assertion)?;
        for (id, unit, value) in values {
            if !self.reviewed_nostd.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed no-std observation `{id}` was recorded more than once"
                ));
            }
            self.scope.record_observation(ObservedObservation::new(
                ObservationId::parse(id).map_err(|error| error.to_string())?,
                unit,
                value,
            ))?;
        }
        Ok(())
    }
}
