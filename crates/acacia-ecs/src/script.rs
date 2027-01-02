//! Script-facing API re-exports.

pub use crate::ActivityPolicy;
pub use crate::CollisionFilter;
pub use crate::ComponentClone;
pub use crate::EnableableComponent;
pub use crate::MapEntities;
pub use crate::PhysicsLayerMask;
pub use crate::TagError;
pub use crate::TagId;
pub use crate::TagMatch;
pub use crate::TagQuery;
pub use crate::TagQueryMode;
pub use crate::TagRegistry;
pub use crate::Tags;
#[cfg(feature = "dimension-2d")]
pub use crate::Transform2D;
#[cfg(feature = "dimension-3d")]
pub use crate::Transform3D;
#[cfg(feature = "dimension-2d")]
pub use crate::WorldTransform2D;
#[cfg(feature = "dimension-3d")]
pub use crate::WorldTransform3D;
pub use crate::component::Component;
pub use crate::layers::PhysicsLayerNames;
