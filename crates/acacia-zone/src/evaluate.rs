#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToGlam;

#[cfg(feature = "dimension-2d")]
use crate::ZoneQuery2D;
#[cfg(feature = "dimension-3d")]
use crate::ZoneQuery3D;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::snapshot::Zones;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::{ZoneError, ZoneLayerMask, ZoneType};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Zones {
    /// The zones covering `point` in the committed 2D snapshot, on the layers
    /// in `layers`.
    #[cfg(feature = "dimension-2d")]
    pub fn query_2d(&self, point: Vector2, layers: ZoneLayerMask) -> Result<ZoneQuery2D<'static>, ZoneError> {
        self.snapshot_2d().query(point.to_glam(), layers)
    }

    /// The zones covering `point` in the committed 3D snapshot, on the layers
    /// in `layers`.
    #[cfg(feature = "dimension-3d")]
    pub fn query_3d(&self, point: Vector3, layers: ZoneLayerMask) -> Result<ZoneQuery3D<'static>, ZoneError> {
        self.snapshot_3d().query(point.to_glam(), layers)
    }

    /// `base` with the overrides of `binding`'s type that the 2D zones covering
    /// `point` hold, resolved the way the type's resolve mode says.
    #[cfg(feature = "dimension-2d")]
    pub fn evaluate_2d<T>(
        &self,
        point: Vector2,
        layers: ZoneLayerMask,
        binding: &ZoneType<T>,
        base: T,
    ) -> Result<T, ZoneError> {
        self.query_2d(point, layers)?.resolve(binding, base, None)
    }

    /// `base` with the overrides of `binding`'s type that the 3D zones covering
    /// `point` hold, resolved the way the type's resolve mode says.
    #[cfg(feature = "dimension-3d")]
    pub fn evaluate_3d<T>(
        &self,
        point: Vector3,
        layers: ZoneLayerMask,
        binding: &ZoneType<T>,
        base: T,
    ) -> Result<T, ZoneError> {
        self.query_3d(point, layers)?.resolve(binding, base, None)
    }
}
