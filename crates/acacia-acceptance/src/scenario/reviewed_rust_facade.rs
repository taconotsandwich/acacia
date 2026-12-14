mod cases;
mod fixture;
mod model;
mod process;

use std::collections::{BTreeSet, HashSet};

use crate::{AcceptanceWorld, FixtureSourceKind, FixtureWorkspace};

use cases::ReviewedRustFacadeScenario;
use fixture::MaterializedProbe;
use process::{CargoAction, FacadeExecution};

const FIXTURE_NAME: &str = "rust_facade";
const CORE_SENTINEL: &str = "acacia-rust-facade-core-ok";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedRustFacadeProbe {
    Core,
    Default,
    Surface,
    DualDimension,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReviewedRustFacadeExecution {
    Build,
    BuildAndRun,
    Resolve,
    Dimension(String),
    SimulationUpdates(u64),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReviewedRustFacadeAssertion {
    CoreSentinel,
    OnlyDirectFirstParty,
    CorePurity,
    DefaultFeatureProjection,
    EngineImplementationProvenance,
    FacadeOnlyImports,
    DimensionRequired(String),
    DimensionForbidden(String),
    Prerequisites(String),
    FeaturePurity,
    SurfaceImports,
    SurfaceDirectDependency,
    NoFacadeOwnedImplementation,
    SurfacePurity,
    DualBodiesFall,
    DualFallDistance,
    DualWorldIsolation,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedRustFacadeDriver {
    scenario: Option<ReviewedRustFacadeScenario>,
    probe: Option<MaterializedProbe>,
    probe_reviewed: bool,
    execution: Option<FacadeExecution>,
    recorded: HashSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_rust_facade(&mut self) -> Result<(), String> {
        if self.reviewed_rust_facade.scenario.is_some() {
            return Err("reviewed Rust facade Background executed more than once".to_owned());
        }
        let scenario = ReviewedRustFacadeScenario::from_world(self)?;
        let identity = self
            .scope
            .fixture_identity(FixtureSourceKind::Local, FIXTURE_NAME)?
            .clone();
        let workspace = FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        self.reviewed_rust_facade.scenario = Some(scenario);
        Ok(())
    }

    pub fn configure_reviewed_rust_facade_core(&mut self) -> Result<(), String> {
        self.configure_reviewed_rust_facade(false, BTreeSet::new())
    }

    pub fn configure_reviewed_rust_facade_defaults(&mut self) -> Result<(), String> {
        self.configure_reviewed_rust_facade(true, BTreeSet::new())
    }

    pub fn configure_reviewed_rust_facade_features(&mut self, value: &str) -> Result<(), String> {
        self.configure_reviewed_rust_facade(false, fixture::parse_feature_set(value)?)
    }

    pub fn configure_reviewed_rust_facade_all_features(&mut self) -> Result<(), String> {
        let reviewed = string_set(model::REVIEWED_FACADE_FEATURES);
        let declared = fixture::declared_facade_features()?;
        if declared != reviewed {
            return Err(format!(
                "declared facade features were {declared:?}, expected reviewed set {reviewed:?}"
            ));
        }
        self.configure_reviewed_rust_facade(false, reviewed)
    }

    pub fn review_configured_rust_facade_probe(&mut self, expected: ReviewedRustFacadeProbe) -> Result<(), String> {
        let scenario = self.require_rust_facade_scenario()?;
        let matches = matches!(
            (scenario, expected),
            (ReviewedRustFacadeScenario::Core, ReviewedRustFacadeProbe::Core)
                | (ReviewedRustFacadeScenario::Default, ReviewedRustFacadeProbe::Default)
                | (ReviewedRustFacadeScenario::Surface, ReviewedRustFacadeProbe::Surface)
                | (
                    ReviewedRustFacadeScenario::DualDimension,
                    ReviewedRustFacadeProbe::DualDimension
                )
        );
        if !matches {
            return Err(format!(
                "reviewed probe kind {expected:?} does not belong to scenario {scenario:?}"
            ));
        }
        let probe = self
            .reviewed_rust_facade
            .probe
            .as_ref()
            .ok_or_else(|| "reviewed Rust facade probe review ran before configuration".to_owned())?;
        fixture::require_imports_only_acacia(&probe.source)?;
        self.reviewed_rust_facade.probe_reviewed = true;
        Ok(())
    }

    pub fn execute_reviewed_rust_facade(&mut self, requested: ReviewedRustFacadeExecution) -> Result<(), String> {
        let scenario = self.require_rust_facade_scenario()?;
        let action = match (scenario, requested) {
            (ReviewedRustFacadeScenario::Core, ReviewedRustFacadeExecution::BuildAndRun) => CargoAction::Run,
            (
                ReviewedRustFacadeScenario::Default | ReviewedRustFacadeScenario::Surface,
                ReviewedRustFacadeExecution::Build,
            ) => CargoAction::Build,
            (ReviewedRustFacadeScenario::Prerequisite(_), ReviewedRustFacadeExecution::Resolve) => {
                CargoAction::MetadataOnly
            }
            (ReviewedRustFacadeScenario::Dimension(case), ReviewedRustFacadeExecution::Dimension(dimension))
                if dimension == case.dimension() =>
            {
                CargoAction::Build
            }
            (ReviewedRustFacadeScenario::DualDimension, ReviewedRustFacadeExecution::SimulationUpdates(60)) => {
                CargoAction::Run
            }
            (_, requested) => {
                return Err(format!(
                    "reviewed Rust facade execution {requested:?} does not belong to {scenario:?}"
                ));
            }
        };
        if self.reviewed_rust_facade.execution.is_some() {
            return Err("reviewed Rust facade When executed more than once".to_owned());
        }
        let probe = self
            .reviewed_rust_facade
            .probe
            .as_ref()
            .ok_or_else(|| "reviewed Rust facade When ran before probe configuration".to_owned())?;
        if scenario.requires_probe_review() && !self.reviewed_rust_facade.probe_reviewed {
            return Err("reviewed Rust facade When ran before its probe-review Given".to_owned());
        }
        let execution = process::execute(&mut self.scope, action, probe.reviewed_lock())?;
        self.reviewed_rust_facade.execution = Some(execution);
        Ok(())
    }

    pub fn record_reviewed_rust_facade(&mut self, assertion: ReviewedRustFacadeAssertion) -> Result<(), String> {
        let scenario = self.require_rust_facade_scenario()?;
        let execution = self
            .reviewed_rust_facade
            .execution
            .as_ref()
            .ok_or_else(|| "reviewed Rust facade Then ran before When".to_owned())?;
        let metadata = execution.metadata();
        let crates_root = fixture::crates_root()?;
        let probe_source = &self
            .reviewed_rust_facade
            .probe
            .as_ref()
            .ok_or_else(|| "reviewed Rust facade Then has no materialized probe".to_owned())?
            .source;
        let id = match (&scenario, &assertion) {
            (ReviewedRustFacadeScenario::Core, ReviewedRustFacadeAssertion::CoreSentinel) => {
                require_exact_stdout(execution.primary_stdout()?, CORE_SENTINEL)?;
                "core.sentinel"
            }
            (ReviewedRustFacadeScenario::Core, ReviewedRustFacadeAssertion::OnlyDirectFirstParty)
            | (ReviewedRustFacadeScenario::Surface, ReviewedRustFacadeAssertion::SurfaceDirectDependency) => {
                metadata.require_only_direct_first_party_dependency(&crates_root)?;
                "direct-first-party.projection"
            }
            (ReviewedRustFacadeScenario::Core, ReviewedRustFacadeAssertion::CorePurity) => {
                metadata.require_core_purity(&crates_root)?;
                "core-closure.purity"
            }
            (ReviewedRustFacadeScenario::Default, ReviewedRustFacadeAssertion::DefaultFeatureProjection) => {
                metadata.require_default_projection()?;
                "default-feature.projection"
            }
            (ReviewedRustFacadeScenario::Default, ReviewedRustFacadeAssertion::EngineImplementationProvenance) => {
                metadata.require_existing_engine_implementations(&crates_root)?;
                "implementation.provenance"
            }
            (ReviewedRustFacadeScenario::Dimension(_), ReviewedRustFacadeAssertion::FacadeOnlyImports) => {
                fixture::require_imports_only_acacia(probe_source)?;
                "imports.provenance"
            }
            (ReviewedRustFacadeScenario::Dimension(case), ReviewedRustFacadeAssertion::DimensionRequired(value)) => {
                let required = require_declared_set(value, case.features())?;
                metadata.require_dimension_required(&required)?;
                "dimension.required-closure"
            }
            (ReviewedRustFacadeScenario::Dimension(case), ReviewedRustFacadeAssertion::DimensionForbidden(value)) => {
                let forbidden = require_declared_set(value, case.forbidden())?;
                metadata.require_dimension_forbidden(&forbidden)?;
                "dimension.forbidden-closure"
            }
            (ReviewedRustFacadeScenario::Prerequisite(case), ReviewedRustFacadeAssertion::Prerequisites(value)) => {
                let expected = require_declared_set(value, case.prerequisites())?;
                metadata.require_prerequisites(case.feature(), &expected)?;
                "prerequisite.projection"
            }
            (ReviewedRustFacadeScenario::Prerequisite(_), ReviewedRustFacadeAssertion::FeaturePurity) => {
                metadata.require_feature_and_package_purity(&crates_root)?;
                "feature.purity"
            }
            (ReviewedRustFacadeScenario::Surface, ReviewedRustFacadeAssertion::SurfaceImports) => {
                fixture::require_imports_only_acacia(probe_source)?;
                metadata.require_reviewed_surface_features()?;
                metadata.require_only_direct_first_party_dependency(&crates_root)?;
                "surface.imports"
            }
            (ReviewedRustFacadeScenario::Surface, ReviewedRustFacadeAssertion::NoFacadeOwnedImplementation) => {
                let count = fixture::facade_owned_declaration_count()?;
                if count != 0 {
                    return Err(format!("facade-owned-implementation.count was {count}; expected 0"));
                }
                "facade-owned-implementation.count"
            }
            (ReviewedRustFacadeScenario::Surface, ReviewedRustFacadeAssertion::SurfacePurity) => {
                metadata.require_feature_and_package_purity(&crates_root)?;
                "surface-closure.purity"
            }
            (ReviewedRustFacadeScenario::DualDimension, ReviewedRustFacadeAssertion::DualBodiesFall) => {
                model::DualDimensionOutput::parse(execution.primary_stdout()?)?.require_both_fell()?;
                "dual-dimension.fall"
            }
            (ReviewedRustFacadeScenario::DualDimension, ReviewedRustFacadeAssertion::DualFallDistance) => {
                model::DualDimensionOutput::parse(execution.primary_stdout()?)?.require_matching_fall_distance()?;
                "dual-dimension.distance-parity"
            }
            (ReviewedRustFacadeScenario::DualDimension, ReviewedRustFacadeAssertion::DualWorldIsolation) => {
                model::DualDimensionOutput::parse(execution.primary_stdout()?)?.require_world_isolation()?;
                "dual-dimension.world-isolation"
            }
            (scenario, assertion) => {
                return Err(format!(
                    "reviewed Rust facade assertion {assertion:?} does not belong to {scenario:?}"
                ));
            }
        };
        if !self.reviewed_rust_facade.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed Rust facade observation `{id}` was recorded more than once"
            ));
        }
        Ok(())
    }

    fn configure_reviewed_rust_facade(
        &mut self,
        default_features: bool,
        features: BTreeSet<String>,
    ) -> Result<(), String> {
        let scenario = self.require_rust_facade_scenario()?;
        if self.reviewed_rust_facade.probe.is_some() {
            return Err("reviewed Rust facade probe was configured more than once".to_owned());
        }
        let expected = scenario.expected_features();
        if default_features != scenario.default_features() || features != expected {
            return Err(format!(
                "requested defaults={default_features}, features={features:?}; reviewed \
                 {scenario:?} requires defaults={}, features={expected:?}",
                scenario.default_features()
            ));
        }
        let declared = fixture::declared_facade_features()?;
        let unknown = features.difference(&declared).cloned().collect::<Vec<_>>();
        if !unknown.is_empty() {
            return Err(format!(
                "reviewed probe selected undeclared facade features {unknown:?}"
            ));
        }
        self.reviewed_rust_facade.probe = Some(fixture::materialize(
            &self.scope,
            default_features,
            &features,
            scenario.source_name(),
        )?);
        Ok(())
    }

    fn require_rust_facade_scenario(&self) -> Result<ReviewedRustFacadeScenario, String> {
        self.reviewed_rust_facade
            .scenario
            .ok_or_else(|| "reviewed Rust facade step ran before Background".to_owned())
    }
}

fn string_set(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn require_declared_set(value: &str, expected: &[&str]) -> Result<BTreeSet<String>, String> {
    let declared = fixture::parse_feature_set(value)?;
    let expected = string_set(expected);
    if declared == expected {
        Ok(declared)
    } else {
        Err(format!("reviewed step declared {declared:?}, expected {expected:?}"))
    }
}

fn require_exact_stdout(bytes: &[u8], sentinel: &str) -> Result<(), String> {
    let expected = format!("{sentinel}\n");
    if bytes == expected.as_bytes() {
        Ok(())
    } else {
        Err(format!(
            "facade probe stdout was {:?}, expected {:?}",
            String::from_utf8_lossy(bytes),
            expected
        ))
    }
}
