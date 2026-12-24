//! Engine-facing 2D skeletal static structure, skin composition, attachments,
//! constraint update-plan compiler, and version-0 binary asset codecs.

pub mod asset;
pub mod attachment;
pub mod codec;
#[cfg(feature = "render")]
pub mod loader;
pub mod pose;
pub mod skin;
pub mod types;

pub use asset::{Skeleton2D, StoredSkeleton2D, UpdateOp2D};
pub use attachment::{
    Attachment2D, BoundingBoxAttachment2D, ClippingAttachment2D, MeshAttachment2D, PathAttachment2D, PointAttachment2D,
    RegionAttachment2D, ResolvedAttachment2D, SkinEntryKey, VertexVertices2D,
};
pub use codec::{SkeletonCodecError, decode_skeleton_2d, decode_skin_2d};
#[cfg(any(feature = "authoring", feature = "render"))]
pub use codec::{encode_skeleton_2d, encode_skin_2d};
#[cfg(feature = "render")]
pub use loader::{Skeleton2DLoader, Skin2DLoader};
pub use pose::{SkeletonPose2D, SlotState2D, compute_bone_world_affine, effective_slot_color};
pub use skin::{
    CustomSkinData2D, CustomSkinHandle2D, CustomSkinTable2D, ResolvedSkinEntry2D, SkeletonCounts2D, Skin2D,
    StoredSkin2D, StoredSkinEntry2D,
};
pub use types::{
    BoneData2D, BoneInheritMode, BonePose2D, IKConstraintData2D, MAX_ATTACHMENT_INDICES_2D, MAX_ATTACHMENT_VERTICES_2D,
    MAX_BONE_INFLUENCES_PER_VERTEX_2D, MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_NAMED_SUBASSETS_2D,
    MAX_SEQUENCE_FRAMES_2D, MAX_SKIN_ENTRIES_2D, MAX_SKINS_2D, MAX_SLOTS_2D, PathConstraintData2D, PathPositionMode,
    PathRotateMode, PathSpacingMode, PhysicsConstraintData2D, SKELETON2D_FORMAT_VERSION, SkeletonValidationError,
    SlotBlendMode, SlotData2D, TransformConstraintData2D,
};

#[cfg(test)]
#[path = "../tests/skeleton/mod.rs"]
mod tests;
