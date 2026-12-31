//! Script-facing API re-exports for `acacia::animation3d` (`Acacia.Engine.Animation3D`).

#[cfg(feature = "runtime")]
pub use crate::AnimationClip3D;
#[cfg(feature = "runtime")]
pub use crate::Animator3D;
#[cfg(feature = "runtime")]
pub use crate::MorphTargetData;
#[cfg(feature = "runtime")]
pub use crate::RetargetMap;
#[cfg(feature = "runtime")]
pub use crate::Skeleton3D;
#[cfg(feature = "runtime")]
pub use crate::Skin3D;
#[cfg(feature = "runtime")]
pub use crate::blend_shapes::BlendShapeError;
#[cfg(all(feature = "native-scripts", feature = "runtime-render"))]
pub use crate::blend_shapes::BlendShapes;
#[cfg(feature = "runtime")]
pub use crate::graph::node::AnimationGraph3D;
#[cfg(feature = "runtime")]
pub use crate::graph::node::ChainIKSolver;
#[cfg(feature = "runtime")]
pub use crate::graph::node::MirrorMapping;
#[cfg(feature = "runtime")]
pub use crate::graph::parameter::AnimationVector3;
#[cfg(feature = "runtime")]
pub use crate::montage::Montage3D;
#[cfg(feature = "runtime")]
pub use crate::motion_matching::database::MotionDatabase;
