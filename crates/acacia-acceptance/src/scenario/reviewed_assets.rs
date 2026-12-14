use std::collections::BTreeSet;

use crate::AcceptanceWorld;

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
            other => Err(format!("reviewed asset binding does not own scenario `{other}`")),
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
            AssetScenario::ReloadSelection => AssetResult::ReloadSelection(reload::execute_selection(adapter)?),
            AssetScenario::ReloadFailure => AssetResult::ReloadFailure(reload::execute_failure(adapter)?),
        };
        self.reviewed_assets.result = Some(result);
        Ok(())
    }

    pub fn record_reviewed_asset_then(&mut self, assertion: ReviewedAssetAssertion) -> Result<(), String> {
        let key = format!("{assertion:?}");
        if !self.reviewed_assets.recorded.insert(key) {
            return Err(format!(
                "reviewed asset assertion `{assertion:?}` was recorded more than once"
            ));
        }
        let result = self
            .reviewed_assets
            .result
            .as_ref()
            .ok_or_else(|| "reviewed asset Then ran before When".to_owned())?;
        match (assertion, result) {
            (ReviewedAssetAssertion::GraphProjection, AssetResult::Graph(result)) => {
                result.validate_reviewed_projections()
            }
            (ReviewedAssetAssertion::GraphParity, AssetResult::Graph(result)) => result.validate_parity(),
            (ReviewedAssetAssertion::ReloadSelectionState, AssetResult::ReloadSelection(result)) => {
                result.validate_state()
            }
            (ReviewedAssetAssertion::ReloadSelectionEvents, AssetResult::ReloadSelection(result)) => {
                result.validate_events()
            }
            (ReviewedAssetAssertion::ReloadFailureMismatch, AssetResult::ReloadFailure(result)) => {
                result.validate_mismatch()
            }
            (ReviewedAssetAssertion::ReloadFailureState, AssetResult::ReloadFailure(result)) => result.validate_state(),
            (ReviewedAssetAssertion::ReloadFailureEvents, AssetResult::ReloadFailure(result)) => {
                result.validate_events()
            }
            (assertion, result) => Err(format!(
                "reviewed asset assertion {assertion:?} does not belong to result {result:?}"
            )),
        }
    }
}
