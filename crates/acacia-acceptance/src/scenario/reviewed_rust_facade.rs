mod cases;
mod fixture;
mod model;
mod process;

use std::collections::{BTreeSet, HashSet};

use crate::{
    AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation,
};

use cases::ReviewedRustFacadeScenario;
use fixture::MaterializedProbe;
use process::{CargoAction, FacadeExecution};

const FIXTURE_NAME: &str = "rust_facade";
const CORE_SENTINEL: &str = "acacia-rust-facade-core-ok";
const ONLY_DIRECT_FIRST_PARTY: &str = "acacia is the only direct first-party dependency";
const CORE_PURITY: &str =
    "no optional facade package, authoring lane, editor crate, or C# scripting host is in the normal closure";
const DEFAULT_PROJECTION: &str =
    "default activates acacia-core, acacia-input, acacia-post, acacia-rendering, acacia-rendering3d, and acacia-window";
const ENGINE_PROVENANCE: &str =
    "every linked first-party implementation resolves to an existing engine crate";
const FACADE_IMPORTS: &str = "all reviewed probe imports resolve only through acacia";
const DIMENSION_REQUIRED: &str =
    "dimension-2d=>acacia-physics2d,acacia-rendering2d; dimension-3d=>acacia-physics3d,acacia-rendering3d";
const DIMENSION_FORBIDDEN: &str =
    "dimension-2d excludes acacia-physics3d,acacia-rendering3d; dimension-3d excludes acacia-physics2d,acacia-rendering2d";
const PREREQUISITE_PROJECTION: &str = "tilemap=>core,rendering,rendering2d; light2d=>core,rendering,rendering2d; terrain=>core,post,rendering,rendering3d; cloth=>core,physics3d,post,rendering,rendering3d; graph=>core,input,rendering,ui,window; video=>audio,core,input,rendering,ui,window; timeline=>animation3d,audio,core,tweening; particles2d=>core,rendering,rendering2d; particles3d=>core,post,rendering,rendering3d";
const FEATURE_PURITY: &str =
    "no authoring, editor, internal runtime, or C# scripting lane is activated";
const SURFACE_IMPORTS: &str =
    "every reviewed facade import compiles with acacia as its sole direct first-party dependency";
const SURFACE_PURITY: &str =
    "the complete facade closure contains no authoring, editor, or C# scripting host dependency";
const DUAL_FALL: &str = "both reviewed bodies fall below authored height 10";
const DUAL_DISTANCE: &str = "2D and 3D fall distances agree within 0.1 world units";
const DUAL_ISOLATION: &str = "neither physics world contains the other dimension's body";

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
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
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

    pub fn review_configured_rust_facade_probe(
        &mut self,
        expected: ReviewedRustFacadeProbe,
    ) -> Result<(), String> {
        let scenario = self.require_rust_facade_scenario()?;
        let matches = matches!(
            (scenario, expected),
            (
                ReviewedRustFacadeScenario::Core,
                ReviewedRustFacadeProbe::Core
            ) | (
                ReviewedRustFacadeScenario::Default,
                ReviewedRustFacadeProbe::Default
            ) | (
                ReviewedRustFacadeScenario::Surface,
                ReviewedRustFacadeProbe::Surface
            ) | (
                ReviewedRustFacadeScenario::DualDimension,
                ReviewedRustFacadeProbe::DualDimension
            )
        );
        if !matches {
            return Err(format!(
                "reviewed probe kind {expected:?} does not belong to scenario {scenario:?}"
            ));
        }
        let probe = self.reviewed_rust_facade.probe.as_ref().ok_or_else(|| {
            "reviewed Rust facade probe review ran before configuration".to_owned()
        })?;
        fixture::require_imports_only_acacia(&probe.source)?;
        self.reviewed_rust_facade.probe_reviewed = true;
        Ok(())
    }

    pub fn execute_reviewed_rust_facade(
        &mut self,
        requested: ReviewedRustFacadeExecution,
    ) -> Result<(), String> {
        let scenario = self.require_rust_facade_scenario()?;
        let action = match (scenario, requested) {
            (ReviewedRustFacadeScenario::Core, ReviewedRustFacadeExecution::BuildAndRun) => {
                CargoAction::Run
            }
            (
                ReviewedRustFacadeScenario::Default | ReviewedRustFacadeScenario::Surface,
                ReviewedRustFacadeExecution::Build,
            ) => CargoAction::Build,
            (ReviewedRustFacadeScenario::Prerequisite(_), ReviewedRustFacadeExecution::Resolve) => {
                CargoAction::MetadataOnly
            }
            (
                ReviewedRustFacadeScenario::Dimension(case),
                ReviewedRustFacadeExecution::Dimension(dimension),
            ) if dimension == case.dimension() => CargoAction::Build,
            (
                ReviewedRustFacadeScenario::DualDimension,
                ReviewedRustFacadeExecution::SimulationUpdates(60),
            ) => CargoAction::Run,
            (_, requested) => {
                return Err(format!(
                    "reviewed Rust facade execution {requested:?} does not belong to {scenario:?}"
                ))
            }
        };
        if self.reviewed_rust_facade.execution.is_some() {
            return Err("reviewed Rust facade When executed more than once".to_owned());
        }
        let probe =
            self.reviewed_rust_facade.probe.as_ref().ok_or_else(|| {
                "reviewed Rust facade When ran before probe configuration".to_owned()
            })?;
        if scenario.requires_probe_review() && !self.reviewed_rust_facade.probe_reviewed {
            return Err("reviewed Rust facade When ran before its probe-review Given".to_owned());
        }
        let execution = process::execute(&mut self.scope, action, probe.reviewed_lock())?;
        self.reviewed_rust_facade.execution = Some(execution);
        Ok(())
    }

    pub fn record_reviewed_rust_facade(
        &mut self,
        assertion: ReviewedRustFacadeAssertion,
    ) -> Result<(), String> {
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
        let (id, unit, value) = match (scenario, assertion) {
            (ReviewedRustFacadeScenario::Core, ReviewedRustFacadeAssertion::CoreSentinel) => (
                "core.sentinel",
                ObservationUnit::Unitless,
                qualified_text(
                    CORE_SENTINEL,
                    require_exact_stdout(execution.primary_stdout()?, CORE_SENTINEL),
                ),
            ),
            (
                ReviewedRustFacadeScenario::Core,
                ReviewedRustFacadeAssertion::OnlyDirectFirstParty,
            )
            | (
                ReviewedRustFacadeScenario::Surface,
                ReviewedRustFacadeAssertion::SurfaceDirectDependency,
            ) => (
                "direct-first-party.projection",
                ObservationUnit::Unitless,
                qualified_text(
                    ONLY_DIRECT_FIRST_PARTY,
                    metadata.require_only_direct_first_party_dependency(&crates_root),
                ),
            ),
            (ReviewedRustFacadeScenario::Core, ReviewedRustFacadeAssertion::CorePurity) => (
                "core-closure.purity",
                ObservationUnit::Unitless,
                qualified_text(CORE_PURITY, metadata.require_core_purity(&crates_root)),
            ),
            (
                ReviewedRustFacadeScenario::Default,
                ReviewedRustFacadeAssertion::DefaultFeatureProjection,
            ) => (
                "default-feature.projection",
                ObservationUnit::Unitless,
                qualified_text(DEFAULT_PROJECTION, metadata.require_default_projection()),
            ),
            (
                ReviewedRustFacadeScenario::Default,
                ReviewedRustFacadeAssertion::EngineImplementationProvenance,
            ) => (
                "implementation.provenance",
                ObservationUnit::Unitless,
                qualified_text(
                    ENGINE_PROVENANCE,
                    metadata.require_existing_engine_implementations(&crates_root),
                ),
            ),
            (
                ReviewedRustFacadeScenario::Dimension(_),
                ReviewedRustFacadeAssertion::FacadeOnlyImports,
            ) => (
                "imports.provenance",
                ObservationUnit::Unitless,
                qualified_text(
                    FACADE_IMPORTS,
                    fixture::require_imports_only_acacia(probe_source),
                ),
            ),
            (
                ReviewedRustFacadeScenario::Dimension(case),
                ReviewedRustFacadeAssertion::DimensionRequired(value),
            ) => (
                "dimension.required-closure",
                ObservationUnit::Unitless,
                qualified_text(
                    DIMENSION_REQUIRED,
                    require_declared_set(&value, case.features())
                        .and_then(|required| metadata.require_dimension_required(&required)),
                ),
            ),
            (
                ReviewedRustFacadeScenario::Dimension(case),
                ReviewedRustFacadeAssertion::DimensionForbidden(value),
            ) => (
                "dimension.forbidden-closure",
                ObservationUnit::Unitless,
                qualified_text(
                    DIMENSION_FORBIDDEN,
                    require_declared_set(&value, case.forbidden())
                        .and_then(|forbidden| metadata.require_dimension_forbidden(&forbidden)),
                ),
            ),
            (
                ReviewedRustFacadeScenario::Prerequisite(case),
                ReviewedRustFacadeAssertion::Prerequisites(value),
            ) => (
                "prerequisite.projection",
                ObservationUnit::Unitless,
                qualified_text(
                    PREREQUISITE_PROJECTION,
                    require_declared_set(&value, case.prerequisites()).and_then(|expected| {
                        metadata.require_prerequisites(case.feature(), &expected)
                    }),
                ),
            ),
            (
                ReviewedRustFacadeScenario::Prerequisite(_),
                ReviewedRustFacadeAssertion::FeaturePurity,
            ) => (
                "feature.purity",
                ObservationUnit::Unitless,
                qualified_text(
                    FEATURE_PURITY,
                    metadata.require_feature_and_package_purity(&crates_root),
                ),
            ),
            (ReviewedRustFacadeScenario::Surface, ReviewedRustFacadeAssertion::SurfaceImports) => (
                "surface.imports",
                ObservationUnit::Unitless,
                qualified_text(
                    SURFACE_IMPORTS,
                    fixture::require_imports_only_acacia(probe_source)
                        .and_then(|()| metadata.require_reviewed_surface_features())
                        .and_then(|()| {
                            metadata.require_only_direct_first_party_dependency(&crates_root)
                        }),
                ),
            ),
            (
                ReviewedRustFacadeScenario::Surface,
                ReviewedRustFacadeAssertion::NoFacadeOwnedImplementation,
            ) => (
                "facade-owned-implementation.count",
                ObservationUnit::Count,
                ObservationValue::U64(fixture::facade_owned_declaration_count()?),
            ),
            (ReviewedRustFacadeScenario::Surface, ReviewedRustFacadeAssertion::SurfacePurity) => (
                "surface-closure.purity",
                ObservationUnit::Unitless,
                qualified_text(
                    SURFACE_PURITY,
                    metadata.require_feature_and_package_purity(&crates_root),
                ),
            ),
            (
                ReviewedRustFacadeScenario::DualDimension,
                ReviewedRustFacadeAssertion::DualBodiesFall,
            ) => (
                "dual-dimension.fall",
                ObservationUnit::Unitless,
                qualified_text(
                    DUAL_FALL,
                    model::DualDimensionOutput::parse(execution.primary_stdout()?)?
                        .require_both_fell(),
                ),
            ),
            (
                ReviewedRustFacadeScenario::DualDimension,
                ReviewedRustFacadeAssertion::DualFallDistance,
            ) => (
                "dual-dimension.distance-parity",
                ObservationUnit::Unitless,
                qualified_text(
                    DUAL_DISTANCE,
                    model::DualDimensionOutput::parse(execution.primary_stdout()?)?
                        .require_matching_fall_distance(),
                ),
            ),
            (
                ReviewedRustFacadeScenario::DualDimension,
                ReviewedRustFacadeAssertion::DualWorldIsolation,
            ) => (
                "dual-dimension.world-isolation",
                ObservationUnit::Unitless,
                qualified_text(
                    DUAL_ISOLATION,
                    model::DualDimensionOutput::parse(execution.primary_stdout()?)?
                        .require_world_isolation(),
                ),
            ),
            (scenario, assertion) => {
                return Err(format!(
                    "reviewed Rust facade assertion {assertion:?} does not belong to {scenario:?}"
                ))
            }
        };
        self.record_rust_facade_observation(id, unit, value)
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
                "requested defaults={default_features}, features={features:?}; reviewed {scenario:?} requires defaults={}, features={expected:?}",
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

    fn record_rust_facade_observation(
        &mut self,
        id: &'static str,
        unit: ObservationUnit,
        value: ObservationValue,
    ) -> Result<(), String> {
        if !self.reviewed_rust_facade.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed Rust facade observation `{id}` was recorded more than once"
            ));
        }
        self.scope.record_observation(ObservedObservation::new(
            ObservationId::parse(id).map_err(|error| error.to_string())?,
            unit,
            value,
        ))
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
        Err(format!(
            "reviewed step declared {declared:?}, expected {expected:?}"
        ))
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

fn qualified_text(expected: &str, result: Result<(), String>) -> ObservationValue {
    ObservationValue::Text(match result {
        Ok(()) => expected.to_owned(),
        Err(error) => error,
    })
}
