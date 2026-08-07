use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality};

use super::{count, entry, text, ClockSpec, ScenarioSpec};
use crate::{AcceptanceEnvironment, ScenarioAdapter};

const ADAPTERS: &[ScenarioAdapter] = &[ScenarioAdapter::CargoProcess];
const NO_CONTROLS: &[super::ControlSpec] = &[];

pub(super) fn entries() -> Vec<super::ScenarioCatalogEntry> {
    vec![
        entry(ScenarioSpec {
            scenario: "rust-facade-core-001",
            requirement: "rust.facade.core-only",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text("core.sentinel", "acacia-rust-facade-core-ok"),
                text(
                    "direct-first-party.projection",
                    "acacia is the only direct first-party dependency",
                ),
                text(
                    "core-closure.purity",
                    "no optional facade package, authoring lane, editor crate, or C# scripting host is in the normal closure",
                ),
            ],
            controls: NO_CONTROLS,
        }),
        entry(ScenarioSpec {
            scenario: "rust-facade-default-001",
            requirement: "rust.facade.default-selection",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text(
                    "default-feature.projection",
                    "default activates acacia-core, acacia-input, acacia-post, acacia-render, acacia-render3d, and acacia-window",
                ),
                text(
                    "implementation.provenance",
                    "every linked first-party implementation resolves to an existing engine crate",
                ),
            ],
            controls: NO_CONTROLS,
        }),
        entry(ScenarioSpec {
            scenario: "rust-facade-dimension-001",
            requirement: "rust.facade.dimension-isolation",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text(
                    "imports.provenance",
                    "all reviewed probe imports resolve only through acacia",
                ),
                text(
                    "dimension.required-closure",
                    "dimension-2d=>acacia-physics2d,acacia-render2d; dimension-3d=>acacia-physics3d,acacia-render3d",
                ),
                text(
                    "dimension.forbidden-closure",
                    "dimension-2d excludes acacia-physics3d,acacia-render3d; dimension-3d excludes acacia-physics2d,acacia-render2d",
                ),
            ],
            controls: NO_CONTROLS,
        }),
        entry(ScenarioSpec {
            scenario: "rust-facade-prerequisites-001",
            requirement: "rust.facade.package-prerequisites",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text(
                    "prerequisite.projection",
                    "tilemap=>core,render,render2d; light2d=>core,render,render2d; terrain=>core,post,render,render3d; cloth=>core,physics3d,post,render,render3d; graph=>core,input,render,ui,window; video=>audio,core,input,render,ui,window; timeline=>animation3d,audio,core; particles2d=>core,render,render2d; particles3d=>core,post,render,render3d",
                ),
                text(
                    "feature.purity",
                    "no authoring, editor, internal runtime, or C# scripting lane is activated",
                ),
            ],
            controls: NO_CONTROLS,
        }),
        entry(ScenarioSpec {
            scenario: "rust-facade-surface-001",
            requirement: "rust.facade.complete-surface",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text(
                    "surface.imports",
                    "every reviewed facade import compiles with acacia as its sole direct first-party dependency",
                ),
                text(
                    "direct-first-party.projection",
                    "acacia is the only direct first-party dependency",
                ),
                count("facade-owned-implementation.count", 0),
                text(
                    "surface-closure.purity",
                    "the complete facade closure contains no authoring, editor, or C# scripting host dependency",
                ),
            ],
            controls: NO_CONTROLS,
        }),
        entry(ScenarioSpec {
            scenario: "rust-facade-dual-dimension-001",
            requirement: "rust.facade.dual-dimension-runtime",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::Metamorphic,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: ADAPTERS,
            capabilities: &[],
            observations: &[
                text(
                    "dual-dimension.fall",
                    "both reviewed bodies fall below authored height 10",
                ),
                text(
                    "dual-dimension.distance-parity",
                    "2D and 3D fall distances agree within 0.1 world units",
                ),
                text(
                    "dual-dimension.world-isolation",
                    "neither physics world contains the other dimension's body",
                ),
            ],
            controls: NO_CONTROLS,
        }),
    ]
}
