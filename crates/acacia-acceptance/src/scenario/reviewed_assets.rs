use std::collections::BTreeSet;

use crate::{
    AcceptanceWorld, ObservationId, ObservationUnit, ObservationValue, ObservedObservation,
};

mod graph;
mod reload;

use graph::GraphResult;
use reload::{ReloadFailureResult, ReloadSelectionResult};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AssetScenario {
    GraphParity,
    ReloadSelection,
    ReloadFailure,
}

impl AssetScenario {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "asset-sync-async-parity-001" => Ok(Self::GraphParity),
            "asset-reload-loader-selection-001" => Ok(Self::ReloadSelection),
            "asset-failed-reload-preservation-001" => Ok(Self::ReloadFailure),
            other => Err(format!(
                "reviewed asset binding does not own scenario `{other}`"
            )),
        }
    }

    const fn expected_given_count(self) -> u8 {
        match self {
            Self::GraphParity => 1,
            Self::ReloadSelection => 2,
            Self::ReloadFailure => 1,
        }
    }
}

#[derive(Clone, Debug)]
enum AssetResult {
    Graph(GraphResult),
    ReloadSelection(ReloadSelectionResult),
    ReloadFailure(ReloadFailureResult),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedAssetAssertion {
    GraphProjection,
    GraphParity,
    ReloadSelectionState,
    ReloadSelectionEvents,
    ReloadFailureMismatch,
    ReloadFailureState,
    ReloadFailureEvents,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedAssetDriver {
    scenario: Option<AssetScenario>,
    given_count: u8,
    result: Option<AssetResult>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_asset_given(&mut self) -> Result<(), String> {
        if self.reviewed_assets.scenario.is_none() {
            let scenario = AssetScenario::parse(self.scope.plan().scenario_id().as_str())?;
            self.scope.install_constructed_workspace()?;
            self.reviewed_assets.scenario = Some(scenario);
        }
        let scenario = self
            .reviewed_assets
            .scenario
            .ok_or_else(|| "reviewed asset scenario was not installed".to_owned())?;
        self.reviewed_assets.given_count = self
            .reviewed_assets
            .given_count
            .checked_add(1)
            .ok_or_else(|| "reviewed asset Given count overflowed".to_owned())?;
        if self.reviewed_assets.given_count > scenario.expected_given_count() {
            return Err(format!(
                "scenario `{}` received more reviewed Given steps than its closed contract",
                self.scope.plan().scenario_id()
            ));
        }

        let adapter = self.scope.asset_server()?;
        match (scenario, self.reviewed_assets.given_count) {
            (AssetScenario::GraphParity, 1) => graph::prepare(adapter),
            (AssetScenario::ReloadSelection, 1) => reload::prepare_selection_loaders(adapter),
            (AssetScenario::ReloadSelection, 2) => reload::load_selection_baseline(adapter),
            (AssetScenario::ReloadFailure, 1) => reload::prepare_failure_baseline(adapter),
            _ => Ok(()),
        }
    }

    pub fn execute_reviewed_asset_when(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_assets
            .scenario
            .ok_or_else(|| "reviewed asset When ran before Given".to_owned())?;
        if self.reviewed_assets.given_count != scenario.expected_given_count() {
            return Err(format!(
                "scenario `{}` executed after {} Given steps; expected {}",
                self.scope.plan().scenario_id(),
                self.reviewed_assets.given_count,
                scenario.expected_given_count()
            ));
        }
        if self.reviewed_assets.result.is_some() {
            return Err("reviewed asset When executed more than once".to_owned());
        }
        let adapter = self.scope.asset_server()?;
        let result = match scenario {
            AssetScenario::GraphParity => AssetResult::Graph(graph::execute(adapter)?),
            AssetScenario::ReloadSelection => {
                AssetResult::ReloadSelection(reload::execute_selection(adapter)?)
            }
            AssetScenario::ReloadFailure => {
                AssetResult::ReloadFailure(reload::execute_failure(adapter)?)
            }
        };
        self.reviewed_assets.result = Some(result);
        Ok(())
    }

    pub fn record_reviewed_asset_then(
        &mut self,
        assertion: ReviewedAssetAssertion,
    ) -> Result<(), String> {
        let observations = self.reviewed_asset_observations(assertion)?;
        for (id, unit, value) in observations {
            if !self.reviewed_assets.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed asset observation `{id}` was recorded more than once"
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

    fn reviewed_asset_observations(
        &self,
        assertion: ReviewedAssetAssertion,
    ) -> Result<Vec<(&'static str, ObservationUnit, ObservationValue)>, String> {
        let result = self
            .reviewed_assets
            .result
            .as_ref()
            .ok_or_else(|| "reviewed asset Then ran before When".to_owned())?;
        match (assertion, result) {
            (ReviewedAssetAssertion::GraphProjection, AssetResult::Graph(result)) => {
                result.validate_reviewed_projections()?;
                Ok(vec![
                    (
                        "sync.graph",
                        ObservationUnit::Unitless,
                        ObservationValue::Text(
                            "exact reviewed diamond dependency graph".to_owned(),
                        ),
                    ),
                    (
                        "sync.payloads",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("exact reviewed asset payloads".to_owned()),
                    ),
                    (
                        "sync.handle-states",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("exact reviewed loaded handle states".to_owned()),
                    ),
                    (
                        "sync.dependencies",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("exact reviewed dependency projection".to_owned()),
                    ),
                    (
                        "async.graph",
                        ObservationUnit::Unitless,
                        ObservationValue::Text(
                            "exact reviewed diamond dependency graph".to_owned(),
                        ),
                    ),
                    (
                        "async.payloads",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("exact reviewed asset payloads".to_owned()),
                    ),
                    (
                        "async.handle-states",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("exact reviewed loaded handle states".to_owned()),
                    ),
                    (
                        "async.dependencies",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("exact reviewed dependency projection".to_owned()),
                    ),
                ])
            }
            (ReviewedAssetAssertion::GraphParity, AssetResult::Graph(result)) => {
                result.validate_parity()?;
                Ok(vec![(
                    "sync-async.full-projection",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(
                        "sync and async graph, payload, handle-state, and dependency projections are identical".to_owned(),
                    ),
                )])
            }
            (
                ReviewedAssetAssertion::ReloadSelectionState,
                AssetResult::ReloadSelection(result),
            ) => {
                result.validate_state()?;
                Ok(vec![
                    (
                        "asset.handle-state",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("loaded".to_owned()),
                    ),
                    (
                        "asset.payload",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("b:new".to_owned()),
                    ),
                ])
            }
            (
                ReviewedAssetAssertion::ReloadSelectionEvents,
                AssetResult::ReloadSelection(result),
            ) => {
                result.validate_events()?;
                Ok(vec![
                    (
                        "events.reloaded-count",
                        ObservationUnit::Count,
                        ObservationValue::U64(result.reloaded_count),
                    ),
                    (
                        "events.reload-failed-count",
                        ObservationUnit::Count,
                        ObservationValue::U64(result.failed_count),
                    ),
                ])
            }
            (ReviewedAssetAssertion::ReloadFailureMismatch, AssetResult::ReloadFailure(result)) => {
                result.validate_mismatch()?;
                Ok(vec![(
                    "reload.error",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(
                        "TypeMismatch with exact asset ID, requested TextAsset, and actual incompatible replacement type".to_owned(),
                    ),
                )])
            }
            (ReviewedAssetAssertion::ReloadFailureState, AssetResult::ReloadFailure(result)) => {
                result.validate_state()?;
                Ok(vec![
                    (
                        "asset.handle-state",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("loaded".to_owned()),
                    ),
                    (
                        "asset.payload",
                        ObservationUnit::Unitless,
                        ObservationValue::Text("old".to_owned()),
                    ),
                ])
            }
            (ReviewedAssetAssertion::ReloadFailureEvents, AssetResult::ReloadFailure(result)) => {
                result.validate_events()?;
                Ok(vec![
                    (
                        "events.reload-failed-count",
                        ObservationUnit::Count,
                        ObservationValue::U64(result.failed_count),
                    ),
                    (
                        "events.reloaded-count",
                        ObservationUnit::Count,
                        ObservationValue::U64(result.reloaded_count),
                    ),
                ])
            }
            (assertion, result) => Err(format!(
                "reviewed asset assertion {assertion:?} does not belong to result {result:?}"
            )),
        }
    }
}
