//! Engine-facing 2D skeletal static structure, skin composition, attachments,
//! constraint update-plan compiler, and version-0 binary asset codecs.

pub mod asset;
pub mod attachment;
pub mod clipping;
pub mod codec;
pub mod constraints;
#[cfg(feature = "render")]
pub mod loader;
pub mod pose;
pub mod runtime_skin;
pub mod skin;
pub mod types;

pub use asset::{Skeleton2D, StoredSkeleton2D, UpdateOp2D};
pub use attachment::{
    Attachment2D, BoundingBoxAttachment2D, ClippingAttachment2D, MeshAttachment2D, PathAttachment2D, PointAttachment2D,
    RegionAttachment2D, ResolvedAttachment2D, SkinEntryKey, VertexVertices2D,
};
pub use clipping::SkeletonClipper2D;
pub use codec::{SkeletonCodecError, decode_skeleton_2d, decode_skin_2d};
#[cfg(any(feature = "authoring", feature = "render"))]
pub use codec::{encode_skeleton_2d, encode_skin_2d};
pub use constraints::{
    FfdLookup2D, IKConstraintOverride2D, PathConstraintOverride2D, PhysicsConstraintOverride2D,
    PhysicsConstraintState2D, SkeletonConstraintContext2D, SkeletonConstraintState2D, TransformConstraintOverride2D,
    evaluate_pose_with_constraints, solve_ik_constraint_2d, solve_path_constraint_2d, solve_physics_constraint_2d,
    solve_transform_constraint_2d,
};
#[cfg(feature = "render")]
pub use loader::{Skeleton2DLoader, Skin2DLoader};
pub use pose::{SkeletonPose2D, SlotState2D, compute_bone_world_affine, effective_slot_color};
pub use runtime_skin::{RuntimeSkin2D, RuntimeSkin2DError};
pub use skin::{
    ResolvedSkinEntry2D, RuntimeSkinData2D, RuntimeSkinHandle2D, RuntimeSkinOwnerRef2D, RuntimeSkinPin2D,
    RuntimeSkinTable2D, SkeletonCounts2D, Skin2D, StoredSkin2D, StoredSkinEntry2D,
};
pub use types::{
    BoneData2D, BoneInheritMode, BonePose2D, IKConstraintData2D, IKConstraintIndex, MAX_ATTACHMENT_INDICES_2D,
    MAX_ATTACHMENT_VERTICES_2D, MAX_BONE_INFLUENCES_PER_VERTEX_2D, MAX_BONES_2D, MAX_CLIPPING_VERTICES_2D,
    MAX_CONSTRAINTS_2D, MAX_NAMED_SUBASSETS_2D, MAX_SEQUENCE_FRAMES_2D, MAX_SKIN_ENTRIES_2D, MAX_SKINS_2D,
    MAX_SLOTS_2D, PathConstraintData2D, PathConstraintIndex, PathPositionMode, PathRotateMode, PathSpacingMode,
    PhysicsConstraintData2D, PhysicsConstraintIndex, SKELETON2D_FORMAT_VERSION, SkeletonValidationError, SlotBlendMode,
    SlotData2D, SlotIndex, TransformConstraintData2D, TransformConstraintIndex,
};

#[cfg(test)]
#[path = "../tests/skeleton/mod.rs"]
mod tests;
