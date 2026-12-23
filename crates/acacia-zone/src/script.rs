//! Script-facing API re-exports.

#[cfg(feature = "dimension-2d")]
pub use crate::Zone2D;
#[cfg(feature = "dimension-3d")]
pub use crate::Zone3D;
pub use crate::ZoneContribution;
pub use crate::ZoneDimension;
pub use crate::ZoneError;
pub use crate::ZoneErrorCode;
pub use crate::ZoneHit;
pub use crate::ZoneLayerMask;
pub use crate::ZoneOverride;
pub use crate::ZoneOverrideRegistry;
pub use crate::ZoneProfile;
pub use crate::ZoneQuery;
#[cfg(feature = "dimension-2d")]
pub use crate::ZoneQuery2D;
#[cfg(feature = "dimension-3d")]
pub use crate::ZoneQuery3D;
pub use crate::ZoneResolveMode;
#[cfg(feature = "dimension-2d")]
pub use crate::ZoneShape2D;
#[cfg(feature = "dimension-3d")]
pub use crate::ZoneShape3D;
pub use crate::ZoneType;
pub use crate::Zones;
pub use acacia_derive::ZoneOverride;
