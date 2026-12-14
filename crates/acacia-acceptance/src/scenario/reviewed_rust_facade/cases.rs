use std::collections::BTreeSet;

use crate::AcceptanceWorld;

use super::{model, string_set};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReviewedRustFacadeScenario {
    Core,
    Default,
    Dimension(DimensionCase),
    Surface,
    DualDimension,
}

impl ReviewedRustFacadeScenario {
    pub(super) fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        let execution = world.scope.plan().execution_id();
        match execution.scenario_id().as_str() {
            "rust-facade-core-001" if execution.case_id().is_none() => Ok(Self::Core),
            "rust-facade-default-001" if execution.case_id().is_none() => Ok(Self::Default),
            "rust-facade-dimension-001" => {
                let case = execution
                    .case_id()
                    .ok_or_else(|| "reviewed Rust facade dimension Outline has no case ID".to_owned())?;
                Ok(Self::Dimension(DimensionCase::parse(case.as_str())?))
            }
            "rust-facade-surface-001" if execution.case_id().is_none() => Ok(Self::Surface),
            "rust-facade-dual-dimension-001" if execution.case_id().is_none() => Ok(Self::DualDimension),
            _ => Err(format!(
                "reviewed Rust facade binding does not own execution `{execution}`"
            )),
        }
    }

    pub(super) const fn source_name(self) -> &'static str {
        match self {
            Self::Core => "core.rs",
            Self::Default => "default.rs",
            Self::Dimension(DimensionCase::TwoDimensional) => "dimension_2d.rs",
            Self::Dimension(DimensionCase::ThreeDimensional) => "dimension_3d.rs",
            Self::Surface => "surface.rs",
            Self::DualDimension => "dual_dimension.rs",
        }
    }

    pub(super) const fn default_features(self) -> bool {
        matches!(self, Self::Default)
    }

    pub(super) fn expected_features(self) -> BTreeSet<String> {
        let values: &[&str] = match self {
            Self::Core | Self::Default => &[],
            Self::Dimension(case) => case.features(),
            Self::Surface => model::REVIEWED_FACADE_FEATURES,
            Self::DualDimension => &["acacia-physics2d", "acacia-physics3d"],
        };
        string_set(values)
    }

    pub(super) const fn requires_probe_review(self) -> bool {
        matches!(self, Self::Core | Self::Default | Self::Surface | Self::DualDimension)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DimensionCase {
    TwoDimensional,
    ThreeDimensional,
}

impl DimensionCase {
    fn parse(case_id: &str) -> Result<Self, String> {
        match case_id {
            "dimension-2d" => Ok(Self::TwoDimensional),
            "dimension-3d" => Ok(Self::ThreeDimensional),
            other => Err(format!(
                "reviewed Rust facade dimension binding does not own case `{other}`"
            )),
        }
    }

    pub(super) const fn dimension(self) -> &'static str {
        match self {
            Self::TwoDimensional => "2D",
            Self::ThreeDimensional => "3D",
        }
    }

    pub(super) const fn features(self) -> &'static [&'static str] {
        match self {
            Self::TwoDimensional => &["acacia-rendering2d", "acacia-physics2d"],
            Self::ThreeDimensional => &["acacia-rendering3d", "acacia-physics3d"],
        }
    }

    pub(super) const fn forbidden(self) -> &'static [&'static str] {
        match self {
            Self::TwoDimensional => &["acacia-rendering3d", "acacia-physics3d"],
            Self::ThreeDimensional => &["acacia-rendering2d", "acacia-physics2d"],
        }
    }
}
