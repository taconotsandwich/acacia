use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::{Mat3, Quat};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::skeleton::Skeleton;

mod apply;
mod chains;
mod compile;
mod lod;
#[cfg(feature = "authoring")]
mod source;
mod validation;

pub use apply::{RetargetBinding, RetargetScratch};
#[cfg(feature = "authoring")]
pub use source::RetargetMapSource;
pub(crate) use validation::skeleton_signature;

#[cfg(test)]
#[path = "tests/retarget/mod.rs"]
mod tests;

const FORMAT_VERSION: u32 = 0;

/// An authored hierarchy path. Names are resolved only when compiling the map.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BonePath(pub Vec<String>);

impl BonePath {
    pub fn new(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self(names.into_iter().map(Into::into).collect())
    }
}

impl std::fmt::Display for BonePath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:?}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnmappedBonePolicy {
    RestPose,
    Reject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetargetTranslation {
    RestPose,
    ScaledDelta,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetBoneMapping {
    pub source: BonePath,
    pub target: BonePath,
    pub optional: bool,
    pub translation: RetargetTranslation,
    pub relative_scale: bool,
}

/// The bones from `root` down its hierarchy to `tip`, both included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetChain {
    pub root: BonePath,
    pub tip: BonePath,
}

/// Maps chains whose bone counts may differ. Each target bone samples the
/// source chain at its normalized rest length along its own chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetChainMapping {
    pub source: RetargetChain,
    pub target: RetargetChain,
    pub optional: bool,
    pub translation: RetargetTranslation,
    pub relative_scale: bool,
    /// Needs a target chain of at least three bones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<RetargetGoal>,
}

/// Where a chain goal puts the target chain's tip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetargetGoalSpace {
    /// The source tip's model-space position, through `rest_alignment`, times
    /// `translation_scale`.
    Model,
    /// The target chain root's retargeted position plus the source root-to-tip
    /// offset, through `rest_alignment`, times the target-to-source chain rest
    /// length ratio.
    ChainRoot,
}

/// After the rotation pass, turns a mapped target chain so its tip reaches a
/// position taken from the source chain. The tip keeps its retargeted
/// model-space rotation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetGoal {
    pub space: RetargetGoalSpace,
    /// Blends from the rotation pass (0) to the solved chain (1).
    pub weight: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetRootMotion {
    pub source: BonePath,
    pub target: BonePath,
}

/// Source data compiled against the referenced skeleton assets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetargetMapDescriptor {
    pub source_skeleton: AssetId,
    pub target_skeleton: AssetId,
    pub mappings: Vec<RetargetBoneMapping>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<RetargetChainMapping>,
    pub unmapped_bones: UnmappedBonePolicy,
    pub rest_alignment: Quat,
    pub translation_scale: f32,
    /// None discards source root motion; transferring it requires an explicit
    /// single-source pair.
    pub root_motion: Option<RetargetRootMotion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetargetBone {
    pub(crate) source: u16,
    pub(crate) target: u16,
    pub(crate) rotation_offset: Quat,
    pub(crate) translation_basis: Mat3,
    pub(crate) translation: RetargetTranslation,
    pub(crate) relative_scale: bool,
    /// A chain bone between two source joints blends toward this second source.
    pub(crate) blend: Option<RetargetBlend>,
}

/// The second source of a chain bone and its corrections, compiled like the
/// first source's.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RetargetBlend {
    pub source: u16,
    /// Strictly between 0 and 1.
    pub weight: f32,
    pub rotation_offset: Quat,
    pub translation_basis: Mat3,
}

impl RetargetBone {
    pub fn source_bone(&self) -> u16 {
        self.source
    }
    pub fn target_bone(&self) -> u16 {
        self.target
    }
    pub fn translation(&self) -> RetargetTranslation {
        self.translation
    }
    pub fn relative_scale(&self) -> bool {
        self.relative_scale
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RootMotionTransfer {
    pub source: u16,
    pub target: u16,
    pub basis: Quat,
    pub scale: f32,
}

/// A compiled chain goal, solved on the target pose after the rotation pass.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ChainGoal {
    /// Target chain bones root to tip, each the parent of the next.
    pub chain: Vec<u16>,
    pub source_root: u16,
    pub source_tip: u16,
    pub space: RetargetGoalSpace,
    pub weight: f32,
    /// `translation_scale` for `Model`; the target over the source chain rest
    /// length for `ChainRoot`.
    pub scale: f32,
    /// The FABRIK tolerance: 1e-4 times the target chain's rest length.
    pub tolerance: f32,
}

/// Compiled, index-addressed map. Source clips and skeletons remain immutable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetargetMap {
    format_version: u32,
    source_skeleton: AssetId,
    target_skeleton: AssetId,
    source_signature: u64,
    target_signature: u64,
    source_bone_count: u16,
    target_bone_count: u16,
    rest_alignment: Quat,
    bones: Vec<RetargetBone>,
    root_motion: Option<RootMotionTransfer>,
    /// Sorted by chain root, so a parent chain solves before its children.
    goals: Vec<ChainGoal>,
}

impl Asset for RetargetMap {
    const TYPE_NAME: &'static str = "acacia.animation3d.retargetmap";
}
impl Resource for RetargetMap {}

impl RetargetMap {
    #[doc(hidden)]
    pub fn source_skeleton(&self) -> AssetId {
        self.source_skeleton
    }
    #[doc(hidden)]
    pub fn target_skeleton(&self) -> AssetId {
        self.target_skeleton
    }
    #[doc(hidden)]
    pub fn bindings(&self) -> &[RetargetBone] {
        &self.bones
    }
    #[doc(hidden)]
    pub fn transfers_root_motion(&self) -> bool {
        self.root_motion.is_some()
    }

    pub(crate) fn goals(&self) -> &[ChainGoal] {
        &self.goals
    }

    /// Whether the target side of this map is `target`, the skeleton asset
    /// `target_id`, as compiled. Binding also validates the source side.
    pub(crate) fn targets(&self, target_id: AssetId, target: &Skeleton) -> bool {
        self.target_skeleton == target_id
            && self.target_bone_count == target.bone_count
            && self.target_signature == validation::skeleton_signature(target)
    }

    #[doc(hidden)]
    pub fn validate_skeletons(&self, source: &Skeleton, target: &Skeleton) -> Result<(), RetargetError> {
        self.validate()?;
        for (side, skeleton, expected, count) in [
            (
                SkeletonSide::Source,
                source,
                self.source_signature,
                self.source_bone_count,
            ),
            (
                SkeletonSide::Target,
                target,
                self.target_signature,
                self.target_bone_count,
            ),
        ] {
            validation::validate_skeleton(skeleton, side)?;
            if skeleton.bone_count != count || validation::skeleton_signature(skeleton) != expected {
                return Err(RetargetError::SkeletonChanged { side });
            }
        }
        let parents = &target.parent_indices;
        if self
            .goals
            .iter()
            .flat_map(|goal| goal.chain.windows(2))
            .any(|link| parents[link[1] as usize] as i32 != link[0] as i32)
        {
            return Err(RetargetError::InvalidMap(
                "each goal chain bone must be the parent of the next".into(),
            ));
        }
        Ok(())
    }
}

pub struct RetargetMapLoader;

impl AssetLoader for RetargetMapLoader {
    type Asset = RetargetMap;

    fn load(&self, bytes: &[u8], context: &mut LoadContext) -> Result<RetargetMap, AssetError> {
        let map: RetargetMap =
            crate::asset_codec::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        map.validate()
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        context.add_dependency(map.source_skeleton);
        if map.target_skeleton != map.source_skeleton {
            context.add_dependency(map.target_skeleton);
        }
        Ok(map)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkeletonSide {
    Source,
    Target,
}

impl std::fmt::Display for SkeletonSide {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Source => "source",
            Self::Target => "target",
        })
    }
}

#[derive(Debug, Clone, Error)]
pub enum RetargetError {
    #[error("invalid {side} pose at bone {bone:?}: {reason}")]
    InvalidPose {
        side: SkeletonSide,
        bone: Option<u16>,
        reason: &'static str,
    },
    #[error("{side} skeleton is invalid: {reason}")]
    InvalidSkeleton { side: SkeletonSide, reason: String },
    #[error("{side} bone path {path} does not exist")]
    MissingBone { side: SkeletonSide, path: BonePath },
    #[error("{side} bone path {path} is ambiguous")]
    AmbiguousBone { side: SkeletonSide, path: BonePath },
    #[error("{side} chain tip {tip} is neither its root {root} nor a descendant of it")]
    ChainTipOutsideRoot {
        side: SkeletonSide,
        root: BonePath,
        tip: BonePath,
    },
    #[error("target bone {bone} has more than one mapping")]
    DuplicateTarget { bone: u16 },
    #[error("target bone {bone} is not mapped and is not explicitly optional")]
    UnmappedTarget { bone: u16 },
    #[error("invalid retarget setting '{field}': {reason}")]
    InvalidSetting { field: &'static str, reason: &'static str },
    #[error("the goal of target chain {root} to {tip} is invalid: {reason}")]
    InvalidGoal {
        root: BonePath,
        tip: BonePath,
        reason: &'static str,
    },
    #[error("{side} skeleton changed; recompile the retarget map against the current asset")]
    SkeletonChanged { side: SkeletonSide },
    #[error("invalid compiled retarget map: {0}")]
    InvalidMap(String),
}
