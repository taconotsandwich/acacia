use std::{collections::BTreeSet, path::PathBuf};

use acacia_asset::ImportTarget;
use acacia_import::HostPluginRole;

use crate::{
    AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation,
};

mod fixture;
mod publication;
mod rejected;
mod supported;
mod terrain;

#[cfg(test)]
pub(in crate::scenario) use fixture::fixture_text;
#[cfg(test)]
pub(in crate::scenario) use publication::PublicationProjection;

const FIXTURE_NAME: &str = "c9_import_workflows";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedImportScenario {
    Supported,
    Rejected(rejected::RejectedImportCase),
    ChangedTerrain,
    NoopTerrain,
}

impl ReviewedImportScenario {
    fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        let execution = world.scope.plan().execution_id();
        match execution.scenario_id().as_str() {
            "import-supported-gltf-001" if execution.case_id().is_none() => Ok(Self::Supported),
            "import-rejected-input-001" => Ok(Self::Rejected(
                rejected::RejectedImportCase::from_execution(execution)?,
            )),
            "import-settings-reimport-001" if execution.case_id().is_none() => {
                Ok(Self::ChangedTerrain)
            }
            "import-noop-reimport-001" if execution.case_id().is_none() => Ok(Self::NoopTerrain),
            other => Err(format!(
                "reviewed import binding does not own execution `{other}`"
            )),
        }
    }
}

#[derive(Debug)]
enum ImportPreparation {
    Supported(fixture::ReviewedModelSource),
    Rejected(rejected::RejectedImportPreparation),
    Terrain(terrain::TerrainBaseline),
}

#[derive(Debug)]
enum ImportObservation {
    Supported(supported::SupportedImportObservation),
    Rejected(rejected::RejectedImportObservation),
    ChangedTerrain(terrain::ChangedTerrainObservation),
    NoopTerrain(terrain::NoopTerrainObservation),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedImportAssertion {
    SupportedDependencies,
    SupportedScene,
    SupportedRegistry,
    RejectedPublication,
    ChangedTerrainIdentity,
    ChangedTerrainSetting,
    ChangedTerrainDigests,
    ChangedTerrainStaleSet,
    NoopResult,
    NoopGeneration,
    NoopChangedAssets,
    NoopArtifacts,
    NoopStaleSet,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedImportDriver {
    scenario: Option<ReviewedImportScenario>,
    preparation: Option<ImportPreparation>,
    observation: Option<ImportObservation>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_supported_import(&mut self) -> Result<(), String> {
        self.require_unprepared_import(ReviewedImportScenario::Supported)?;
        let (_project, source) = self.install_import_project(
            &["acacia-rendering", "acacia-import-gltf"],
            |_, scenario_root| fixture::materialize_model_source(scenario_root),
        )?;
        self.open_import_service()?;
        require_scenario_path(&self.scope, &source.gltf)?;
        self.reviewed_imports.scenario = Some(ReviewedImportScenario::Supported);
        self.reviewed_imports.preparation = Some(ImportPreparation::Supported(source));
        Ok(())
    }

    pub fn prepare_reviewed_rejected_import(&mut self, declared_input: &str) -> Result<(), String> {
        let scenario = ReviewedImportScenario::from_world(self)?;
        let ReviewedImportScenario::Rejected(case) = scenario else {
            return Err(format!(
                "rejected-import Given does not belong to {scenario:?}"
            ));
        };
        self.require_unprepared_import(scenario)?;
        if declared_input != case.input_text() {
            return Err(format!(
                "reviewed rejected-import case declares input `{declared_input}`, expected `{}`",
                case.input_text()
            ));
        }
        let (project, source) = self
            .install_import_project(&["acacia-import-gltf"], |project, _| {
                fixture::materialize_rejected_source(project, case.file_name())
            })?;
        let preparation = rejected::prepare(&project, source)?;
        self.open_import_service()?;
        self.reviewed_imports.scenario = Some(scenario);
        self.reviewed_imports.preparation = Some(ImportPreparation::Rejected(preparation));
        Ok(())
    }

    pub fn prepare_reviewed_changed_terrain(&mut self) -> Result<(), String> {
        self.prepare_reviewed_terrain(ReviewedImportScenario::ChangedTerrain)
    }

    pub fn prepare_reviewed_noop_terrain(&mut self) -> Result<(), String> {
        self.prepare_reviewed_terrain(ReviewedImportScenario::NoopTerrain)
    }

    pub fn execute_reviewed_supported_import(&mut self) -> Result<(), String> {
        self.require_import_execution(ReviewedImportScenario::Supported)?;
        let preparation = self.take_import_preparation()?;
        let ImportPreparation::Supported(source) = preparation else {
            return Err("supported-import When observed non-model preparation".to_owned());
        };
        let project = self.import_project_root()?;
        let observation = {
            let service = self.scope.import_process()?.service()?;
            supported::execute(&project, &source, &service)?
        };
        self.reviewed_imports.observation = Some(ImportObservation::Supported(observation));
        Ok(())
    }

    pub fn execute_reviewed_rejected_import(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_imports
            .scenario
            .ok_or_else(|| "rejected-import When ran before Given".to_owned())?;
        let ReviewedImportScenario::Rejected(case) = scenario else {
            return Err(format!(
                "rejected-import When does not belong to {scenario:?}"
            ));
        };
        self.require_import_execution(scenario)?;
        let preparation = self.take_import_preparation()?;
        let ImportPreparation::Rejected(preparation) = preparation else {
            return Err("rejected-import When observed non-rejection preparation".to_owned());
        };
        let project = self.import_project_root()?;
        let observation = {
            let service = self.scope.import_process()?.service()?;
            rejected::execute(&project, case, preparation, &service)?
        };
        self.reviewed_imports.observation = Some(ImportObservation::Rejected(observation));
        Ok(())
    }

    pub fn execute_reviewed_changed_terrain(&mut self) -> Result<(), String> {
        self.execute_reviewed_terrain(ReviewedImportScenario::ChangedTerrain)
    }

    pub fn execute_reviewed_noop_terrain(&mut self) -> Result<(), String> {
        self.execute_reviewed_terrain(ReviewedImportScenario::NoopTerrain)
    }

    pub fn record_reviewed_rejected_failure(
        &mut self,
        phase: &str,
        kind: &str,
    ) -> Result<(), String> {
        let observation = match self.reviewed_imports.observation.as_ref() {
            Some(ImportObservation::Rejected(observation)) => observation,
            Some(_) => return Err("rejected-import Then observed another import result".to_owned()),
            None => return Err("rejected-import Then ran before When".to_owned()),
        };
        let (id, value) = observation.failure_observation(phase, kind)?;
        self.record_import_observations(vec![(id, ObservationUnit::Unitless, value)])
    }

    pub fn record_reviewed_rejected_context(&mut self, context: &str) -> Result<(), String> {
        let observation = match self.reviewed_imports.observation.as_ref() {
            Some(ImportObservation::Rejected(observation)) => observation,
            Some(_) => return Err("rejected-import Then observed another import result".to_owned()),
            None => return Err("rejected-import Then ran before When".to_owned()),
        };
        let (id, value) = observation.context_observation(context)?;
        self.record_import_observations(vec![(id, ObservationUnit::Unitless, value)])
    }

    pub fn record_reviewed_import(
        &mut self,
        assertion: ReviewedImportAssertion,
    ) -> Result<(), String> {
        let observations = match (&self.reviewed_imports.observation, assertion) {
            (
                Some(ImportObservation::Supported(observation)),
                ReviewedImportAssertion::SupportedDependencies,
            ) => unitless(observation.dependency_observations()),
            (
                Some(ImportObservation::Supported(observation)),
                ReviewedImportAssertion::SupportedScene,
            ) => unitless(vec![observation.scene_observation()]),
            (
                Some(ImportObservation::Supported(observation)),
                ReviewedImportAssertion::SupportedRegistry,
            ) => unitless(observation.registry_observations()),
            (
                Some(ImportObservation::Rejected(observation)),
                ReviewedImportAssertion::RejectedPublication,
            ) => observation.publication_observations()?,
            (
                Some(ImportObservation::ChangedTerrain(observation)),
                ReviewedImportAssertion::ChangedTerrainIdentity,
            ) => unitless(vec![observation.identity_observation()]),
            (
                Some(ImportObservation::ChangedTerrain(observation)),
                ReviewedImportAssertion::ChangedTerrainSetting,
            ) => vec![observation.setting_observation()],
            (
                Some(ImportObservation::ChangedTerrain(observation)),
                ReviewedImportAssertion::ChangedTerrainDigests,
            ) => unitless(observation.digest_observations()),
            (
                Some(ImportObservation::ChangedTerrain(observation)),
                ReviewedImportAssertion::ChangedTerrainStaleSet,
            ) => vec![observation.stale_observation()],
            (
                Some(ImportObservation::NoopTerrain(observation)),
                ReviewedImportAssertion::NoopResult,
            ) => unitless(vec![observation.result_observation()]),
            (
                Some(ImportObservation::NoopTerrain(observation)),
                ReviewedImportAssertion::NoopGeneration,
            ) => unitless(observation.generation_observations()),
            (
                Some(ImportObservation::NoopTerrain(observation)),
                ReviewedImportAssertion::NoopChangedAssets,
            ) => vec![observation.changed_asset_observation()],
            (
                Some(ImportObservation::NoopTerrain(observation)),
                ReviewedImportAssertion::NoopArtifacts,
            ) => unitless(vec![observation.artifact_observation()]),
            (
                Some(ImportObservation::NoopTerrain(observation)),
                ReviewedImportAssertion::NoopStaleSet,
            ) => vec![observation.stale_observation()],
            (None, _) => return Err("reviewed import Then ran before When".to_owned()),
            _ => {
                return Err(format!(
                    "reviewed import assertion {assertion:?} does not belong to the active result"
                ));
            }
        };
        self.record_import_observations(observations)
    }

    fn prepare_reviewed_terrain(&mut self, scenario: ReviewedImportScenario) -> Result<(), String> {
        self.require_unprepared_import(scenario)?;
        let (project, source) = self
            .install_import_project(&["acacia-rendering", "acacia-terrain3d"], |project, _| {
                fixture::materialize_terrain(project)
            })?;
        self.open_import_service()?;
        let baseline = {
            let service = self.scope.import_process()?.service()?;
            terrain::prepare_baseline(&project, source, &service)?
        };
        self.reviewed_imports.scenario = Some(scenario);
        self.reviewed_imports.preparation = Some(ImportPreparation::Terrain(baseline));
        Ok(())
    }

    fn execute_reviewed_terrain(&mut self, scenario: ReviewedImportScenario) -> Result<(), String> {
        self.require_import_execution(scenario)?;
        let preparation = self.take_import_preparation()?;
        let ImportPreparation::Terrain(baseline) = preparation else {
            return Err("terrain When observed non-terrain preparation".to_owned());
        };
        let project = self.import_project_root()?;
        let observation = {
            let service = self.scope.import_process()?.service()?;
            match scenario {
                ReviewedImportScenario::ChangedTerrain => ImportObservation::ChangedTerrain(
                    terrain::execute_changed(&project, &service, &baseline)?,
                ),
                ReviewedImportScenario::NoopTerrain => ImportObservation::NoopTerrain(
                    terrain::execute_noop(&project, &service, &baseline)?,
                ),
                _ => return Err(format!("terrain When does not own {scenario:?}")),
            }
        };
        self.reviewed_imports.observation = Some(observation);
        Ok(())
    }

    fn install_import_project<T>(
        &mut self,
        packages: &[&str],
        prepare: impl FnOnce(&std::path::Path, &std::path::Path) -> Result<T, String>,
    ) -> Result<(PathBuf, T), String> {
        let identity = self
            .scope
            .fixture_identity(FixtureSourceKind::Local, FIXTURE_NAME)?
            .clone();
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        let project = workspace.working_root().to_owned();
        let scenario_root = workspace.scenario_root().to_owned();
        fixture::write_project_manifest(&project, packages)?;
        let prepared = prepare(&project, &scenario_root)?;
        self.scope.install_fixture(workspace)?;
        Ok((project, prepared))
    }

    fn open_import_service(&self) -> Result<(), String> {
        self.scope
            .import_process()?
            .open_service(HostPluginRole::Client, &ImportTarget::default())
    }

    fn import_project_root(&self) -> Result<PathBuf, String> {
        self.scope
            .workspace_paths()
            .map(|(project, _)| project.to_owned())
            .ok_or_else(|| "reviewed import has no installed project workspace".to_owned())
    }

    fn require_unprepared_import(&self, expected: ReviewedImportScenario) -> Result<(), String> {
        if self.reviewed_imports.scenario.is_some()
            || self.reviewed_imports.preparation.is_some()
            || self.reviewed_imports.observation.is_some()
        {
            return Err("reviewed import Given executed more than once".to_owned());
        }
        let actual = ReviewedImportScenario::from_world(self)?;
        if actual != expected {
            return Err(format!(
                "reviewed import Given expected {expected:?}, observed {actual:?}"
            ));
        }
        Ok(())
    }

    fn require_import_execution(&self, expected: ReviewedImportScenario) -> Result<(), String> {
        let actual = self
            .reviewed_imports
            .scenario
            .ok_or_else(|| "reviewed import When ran before Given".to_owned())?;
        if actual != expected {
            return Err(format!(
                "reviewed import When expected {expected:?}, observed {actual:?}"
            ));
        }
        if self.reviewed_imports.observation.is_some() {
            return Err("reviewed import When executed more than once".to_owned());
        }
        Ok(())
    }

    fn take_import_preparation(&mut self) -> Result<ImportPreparation, String> {
        self.reviewed_imports
            .preparation
            .take()
            .ok_or_else(|| "reviewed import When has no prepared input".to_owned())
    }

    fn record_import_observations(
        &mut self,
        observations: Vec<(&'static str, ObservationUnit, ObservationValue)>,
    ) -> Result<(), String> {
        for (id, unit, value) in observations {
            if !self.reviewed_imports.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed import observation `{id}` was recorded more than once"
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

fn unitless(
    observations: Vec<(&'static str, ObservationValue)>,
) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
    observations
        .into_iter()
        .map(|(id, value)| (id, ObservationUnit::Unitless, value))
        .collect()
}

fn qualified_text(expected: &str, result: Result<(), String>) -> ObservationValue {
    ObservationValue::Text(match result {
        Ok(()) => expected.to_owned(),
        Err(error) => error,
    })
}

fn require_scenario_path(
    scope: &crate::ScenarioScope,
    path: &std::path::Path,
) -> Result<(), String> {
    let (_, scenario_root) = scope
        .workspace_paths()
        .ok_or_else(|| "reviewed import has no installed scenario root".to_owned())?;
    if path.starts_with(scenario_root) {
        Ok(())
    } else {
        Err(format!(
            "reviewed import path {} escaped scenario root {}",
            path.display(),
            scenario_root.display()
        ))
    }
}
