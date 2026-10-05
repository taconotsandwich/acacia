use std::collections::BTreeSet;

use crate::AcceptanceWorld;

use super::{model, string_set};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReviewedRustFacadeScenario {
    Core,
    Default,
    Dimension(DimensionCase),
    Prerequisite(PrerequisiteCase),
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
                let case = execution.case_id().ok_or_else(|| {
                    "reviewed Rust facade dimension Outline has no case ID".to_owned()
                })?;
                Ok(Self::Dimension(DimensionCase::parse(case.as_str())?))
            }
            "rust-facade-prerequisites-001" => {
                let case = execution.case_id().ok_or_else(|| {
                    "reviewed Rust facade prerequisite Outline has no case ID".to_owned()
                })?;
                Ok(Self::Prerequisite(PrerequisiteCase::parse(case.as_str())?))
            }
            "rust-facade-surface-001" if execution.case_id().is_none() => Ok(Self::Surface),
            "rust-facade-dual-dimension-001" if execution.case_id().is_none() => {
                Ok(Self::DualDimension)
            }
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
            Self::Prerequisite(_) => "metadata.rs",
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
            Self::Prerequisite(case) => &[case.feature()],
            Self::Surface => model::REVIEWED_FACADE_FEATURES,
            Self::DualDimension => &["acacia-physics2d", "acacia-physics3d"],
        };
        string_set(values)
    }

    pub(super) const fn requires_probe_review(self) -> bool {
        matches!(
            self,
            Self::Core | Self::Default | Self::Surface | Self::DualDimension
        )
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PrerequisiteCase {
    Tilemap,
    Light2d,
    Terrain,
    Cloth,
    Graph,
    Video,
    Timeline,
    Particles2d,
    Particles3d,
}

impl PrerequisiteCase {
    fn parse(case_id: &str) -> Result<Self, String> {
        match case_id {
            "tilemap" => Ok(Self::Tilemap),
            "light2d" => Ok(Self::Light2d),
            "terrain" => Ok(Self::Terrain),
            "cloth" => Ok(Self::Cloth),
            "graph" => Ok(Self::Graph),
            "video" => Ok(Self::Video),
            "timeline" => Ok(Self::Timeline),
            "particles2d" => Ok(Self::Particles2d),
            "particles3d" => Ok(Self::Particles3d),
            other => Err(format!(
                "reviewed Rust facade prerequisite binding does not own case `{other}`"
            )),
        }
    }

    pub(super) const fn feature(self) -> &'static str {
        match self {
            Self::Tilemap => "acacia-tilemap",
            Self::Light2d => "acacia-lighting2d",
            Self::Terrain => "acacia-terrain3d",
            Self::Cloth => "acacia-cloth",
            Self::Graph => "acacia-graph",
            Self::Video => "acacia-video",
            Self::Timeline => "acacia-timeline",
            Self::Particles2d => "acacia-particles2d",
            Self::Particles3d => "acacia-particles3d",
        }
    }

    pub(super) const fn prerequisites(self) -> &'static [&'static str] {
        match self {
            Self::Tilemap | Self::Light2d | Self::Particles2d => {
                &["acacia-core", "acacia-rendering", "acacia-rendering2d"]
            }
            Self::Terrain | Self::Particles3d => &[
                "acacia-core",
                "acacia-post",
                "acacia-rendering",
                "acacia-rendering3d",
            ],
            Self::Cloth => &[
                "acacia-core",
                "acacia-physics3d",
                "acacia-post",
                "acacia-rendering",
                "acacia-rendering3d",
            ],
            Self::Graph => &[
                "acacia-core",
                "acacia-input",
                "acacia-rendering",
                "acacia-ui",
                "acacia-window",
            ],
            Self::Video => &[
                "acacia-audio",
                "acacia-core",
                "acacia-input",
                "acacia-rendering",
                "acacia-ui",
                "acacia-window",
            ],
            Self::Timeline => &[
                "acacia-animation3d",
                "acacia-audio",
                "acacia-core",
                "acacia-tweening",
            ],
        }
    }
}
