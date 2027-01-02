//! Core static descriptors, bounds caps, and validation errors for 2D skeletons.

use acacia_core::engine::ToGlam;
use std::fmt;

use acacia_core::{Color, NodePose2D, Vector2};
use glam::{Affine2, Vec2};
use serde::{Deserialize, Serialize};

pub const SKELETON2D_FORMAT_VERSION: u32 = 0;

pub const MAX_BONES_2D: usize = 2048;
pub const MAX_SLOTS_2D: usize = 4096;
pub const MAX_SKINS_2D: usize = 512;
pub const MAX_SKIN_ENTRIES_2D: usize = 16_384;
pub const MAX_ATTACHMENT_VERTICES_2D: usize = 16_384;
pub const MAX_ATTACHMENT_INDICES_2D: usize = 49_152;
pub const MAX_CLIPPING_VERTICES_2D: usize = 256;
pub const MAX_BONE_INFLUENCES_PER_VERTEX_2D: usize = 16;
pub const MAX_CONSTRAINTS_2D: usize = 512;
pub const MAX_NAMED_SUBASSETS_2D: usize = 4096;
pub const MAX_SEQUENCE_FRAMES_2D: usize = 4096;

/// How a 2D bone inherits its parent's world transform.
#[repr(u8)]
#[non_exhaustive]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoneInheritMode {
    #[default]
    Normal = 0,
    OnlyTranslation = 1,
    NoRotationOrReflection = 2,
    NoScale = 3,
    NoScaleOrReflection = 4,
}

/// Per-slot color blending mode in the 2D skeletal painter stream.
#[repr(u8)]
#[non_exhaustive]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotBlendMode {
    #[default]
    Normal = 0,
    Additive = 1,
    Multiply = 2,
    Screen = 3,
}

/// A slot of a 2D skeleton, by its position in the skeleton's slot list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SlotIndex {
    pub value: u16,
}

/// An IK constraint of a 2D skeleton, by its position in the skeleton's IK list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IKConstraintIndex {
    pub value: u16,
}

/// A transform constraint of a 2D skeleton, by its position in the skeleton's transform constraint list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TransformConstraintIndex {
    pub value: u16,
}

/// A path constraint of a 2D skeleton, by its position in the skeleton's path constraint list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PathConstraintIndex {
    pub value: u16,
}

/// A physics constraint of a 2D skeleton, by its position in the skeleton's physics constraint list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PhysicsConstraintIndex {
    pub value: u16,
}

/// Local 2D bone pose extending [`NodePose2D`] with X/Y shear angles in radians.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BonePose2D {
    pub trs: NodePose2D,
    pub shear: Vector2,
}

impl BonePose2D {
    /// Replaces [`Self::trs`].
    pub fn with_trs(mut self, trs: NodePose2D) -> Self {
        self.trs = trs;
        self
    }

    /// Replaces [`Self::shear`].
    pub fn with_shear(mut self, shear: Vector2) -> Self {
        self.shear = shear;
        self
    }
}

impl Default for BonePose2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl BonePose2D {
    pub const IDENTITY: Self = Self {
        trs: NodePose2D::IDENTITY,
        shear: Vector2::ZERO,
    };

    pub const fn new(trs: NodePose2D, shear: Vector2) -> Self {
        Self { trs, shear }
    }

    pub(crate) fn is_finite(self) -> bool {
        self.trs.position.is_finite()
            && self.trs.rotation.is_finite()
            && self.trs.scale.is_finite()
            && self.shear.is_finite()
    }

    /// Converts this local bone pose into a 2x3 affine matrix, delegating to
    /// [`NodePose2D::to_affine`] when unsheared and applying X/Y shear angles
    /// in radians when sheared.
    pub(crate) fn to_affine(self) -> Affine2 {
        if self.shear.to_glam() == Vec2::ZERO {
            return self.trs.to_matrix().to_glam();
        }
        let rx = self.trs.rotation + self.shear.x;
        let ry = self.trs.rotation + core::f32::consts::FRAC_PI_2 + self.shear.y;
        let (sx_sin, sx_cos) = rx.sin_cos();
        let (sy_sin, sy_cos) = ry.sin_cos();
        Affine2::from_cols(
            Vec2::new(sx_cos * self.trs.scale.x, sx_sin * self.trs.scale.x),
            Vec2::new(sy_cos * self.trs.scale.y, sy_sin * self.trs.scale.y),
            self.trs.position.to_glam(),
        )
    }
}

/// Immutable authored definition of one bone in a [`super::Skeleton2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoneData2D {
    pub name: String,
    pub parent: Option<u16>,
    pub length: f32,
    pub setup: BonePose2D,
    pub inherit: BoneInheritMode,
    pub skin_required: bool,
}

/// Immutable authored definition of one draw-ordered slot on a [`super::Skeleton2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotData2D {
    pub name: String,
    pub bone: u16,
    pub attachment: Option<String>,
    pub color: Color,
    pub dark_color: Option<Color>,
    pub blend_mode: SlotBlendMode,
}

/// Authored 1-bone or 2-bone analytic IK constraint definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IKConstraintData2D {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bones: Vec<u16>,
    pub target: u16,
    pub bend_direction: i8,
    pub compress: bool,
    pub stretch: bool,
    pub uniform: bool,
    pub softness: f32,
    pub mix: f32,
}

/// Authored bone-to-bone transform copy/offset constraint definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransformConstraintData2D {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bones: Vec<u16>,
    pub target: u16,
    pub offset: BonePose2D,
    pub local: bool,
    pub relative: bool,
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: f32,
    pub mix_scale_x: f32,
    pub mix_scale_y: f32,
    pub mix_shear_y: f32,
}

#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathPositionMode {
    Fixed = 0,
    #[default]
    Percent = 1,
}

#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathSpacingMode {
    #[default]
    Length = 0,
    Fixed = 1,
    Percent = 2,
    Proportional = 3,
}

#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathRotateMode {
    #[default]
    Tangent = 0,
    Chain = 1,
    ChainScale = 2,
}

/// Authored deformable-path constraint definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathConstraintData2D {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bones: Vec<u16>,
    pub target_slot: u16,
    pub position_mode: PathPositionMode,
    pub spacing_mode: PathSpacingMode,
    pub rotate_mode: PathRotateMode,
    pub offset_rotation: f32,
    pub position: f32,
    pub spacing: f32,
    pub mix_rotate: f32,
    pub mix_x: f32,
    pub mix_y: f32,
}

/// Authored spring-pendulum bone physics constraint definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsConstraintData2D {
    pub name: String,
    pub order: u32,
    pub skin_required: bool,
    pub bone: u16,
    pub inertia: f32,
    pub strength: f32,
    pub damping: f32,
    pub mass_inverse: f32,
    pub wind: f32,
    pub gravity: f32,
    pub mix: f32,
    pub limit: f32,
    pub x: f32,
    pub y: f32,
    pub rotate: f32,
    pub scale_x: f32,
    pub shear_x: f32,
    pub tx_global: bool,
    pub ty_global: bool,
    pub rotate_global: bool,
    pub scale_x_global: bool,
    pub shear_x_global: bool,
    pub wind_global: bool,
    pub gravity_global: bool,
    pub mix_global: bool,
}

/// Validation failure when decoding or constructing a 2D skeleton or skin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkeletonValidationError {
    UnsupportedVersion(u32),
    EmptyBones,
    TooManyBones(usize),
    EmptyBoneName(u16),
    DuplicateBoneName(String),
    InvalidParentOrder {
        bone: u16,
        parent: u16,
    },
    InvalidBonePose(u16),
    TooManySlots(usize),
    EmptySlotName(u16),
    DuplicateSlotName(String),
    SlotBoneOutOfRange {
        slot: u16,
        bone: u16,
    },
    InvalidSlotColor(u16),
    TooManyConstraints(usize),
    EmptyConstraintName,
    DuplicateConstraintName(String),
    ConstraintTargetOutOfRange {
        name: String,
        index: u16,
    },
    InvalidIKChain(String),
    InvalidConstraintBoneList(String),
    InvalidConstraintParameter(String),
    InvalidSubassetDirectory(usize),
    TooManySkinEntries(usize),
    SkinSkeletonMismatch,
    SkinBoneOutOfRange(u16),
    SkinConstraintOutOfRange(u16),
    SkinSlotOutOfRange(u16),
    EmptySkinEntryName(u16),
    DuplicateSkinEntry {
        slot: u16,
        name: String,
    },
    InvalidAttachmentGeometry {
        slot: u16,
        name: String,
        reason: &'static str,
    },
}

impl fmt::Display for SkeletonValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(f, "unsupported format version {v}; expected 0"),
            Self::EmptyBones => write!(f, "skeleton must declare at least one bone"),
            Self::TooManyBones(n) => write!(f, "bone count {n} exceeds maximum {MAX_BONES_2D}"),
            Self::EmptyBoneName(b) => write!(f, "bone {b} has an empty name"),
            Self::DuplicateBoneName(name) => write!(f, "duplicate bone name '{name}'"),
            Self::InvalidParentOrder { bone, parent } => {
                write!(
                    f,
                    "bone {bone} references parent {parent}, which is not an earlier bone"
                )
            }
            Self::InvalidBonePose(b) => write!(f, "bone {b} contains a non-finite transform or negative length"),
            Self::TooManySlots(n) => write!(f, "slot count {n} exceeds maximum {MAX_SLOTS_2D}"),
            Self::EmptySlotName(s) => write!(f, "slot {s} has an empty name"),
            Self::DuplicateSlotName(name) => write!(f, "duplicate slot name '{name}'"),
            Self::SlotBoneOutOfRange { slot, bone } => {
                write!(f, "slot {slot} references out-of-range bone {bone}")
            }
            Self::InvalidSlotColor(s) => write!(f, "slot {s} contains a color channel outside 0..=1"),
            Self::TooManyConstraints(n) => write!(f, "constraint count {n} exceeds maximum {MAX_CONSTRAINTS_2D}"),
            Self::EmptyConstraintName => write!(f, "constraint has an empty name"),
            Self::DuplicateConstraintName(name) => write!(f, "duplicate constraint name '{name}'"),
            Self::ConstraintTargetOutOfRange { name, index } => {
                write!(f, "constraint '{name}' references out-of-range bone or slot {index}")
            }
            Self::InvalidIKChain(name) => {
                write!(
                    f,
                    "IK constraint '{name}' must constrain 1 or 2 parent-child bones with bend -1 or 1"
                )
            }
            Self::InvalidConstraintBoneList(name) => {
                write!(
                    f,
                    "constraint '{name}' has an empty, oversized, repeated, or child-first bone list"
                )
            }
            Self::InvalidConstraintParameter(name) => {
                write!(
                    f,
                    "constraint '{name}' contains non-finite parameters or negative limit/softness"
                )
            }
            Self::InvalidSubassetDirectory(n) => {
                write!(
                    f,
                    "subasset directory count {n} exceeds cap or contains empty/duplicate entries"
                )
            }
            Self::TooManySkinEntries(n) => write!(f, "skin entry count {n} exceeds maximum {MAX_SKIN_ENTRIES_2D}"),
            Self::SkinSkeletonMismatch => write!(f, "skin belongs to another skeleton"),
            Self::SkinBoneOutOfRange(b) => write!(f, "skin references out-of-range bone {b}"),
            Self::SkinConstraintOutOfRange(c) => write!(f, "skin references out-of-range constraint {c}"),
            Self::SkinSlotOutOfRange(s) => write!(f, "skin entry references out-of-range slot {s}"),
            Self::EmptySkinEntryName(s) => write!(f, "skin entry on slot {s} has an empty attachment key"),
            Self::DuplicateSkinEntry { slot, name } => {
                write!(f, "duplicate skin entry '{name}' on slot {slot}")
            }
            Self::InvalidAttachmentGeometry { slot, name, reason } => {
                write!(
                    f,
                    "attachment '{name}' on slot {slot} failed geometry validation: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for SkeletonValidationError {}

pub(crate) fn is_valid_unit_color(color: Color) -> bool {
    let channels = [color.r(), color.g(), color.b(), color.a()];
    channels.into_iter().all(|c| c.is_finite() && (0.0..=1.0).contains(&c))
}
