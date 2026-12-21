#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::World;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::engine::Zones;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::{ZoneError, ZoneLayerMask, ZoneType};
#[cfg(feature = "dimension-2d")]
use crate::{ZoneQuery2D, ZoneSnapshot2D};
#[cfg(feature = "dimension-3d")]
use crate::{ZoneQuery3D, ZoneSnapshot3D};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Zones {
    /// Evaluates a 2D point query against the latest committed 2D zone snapshot.
    #[cfg(feature = "dimension-2d")]
    pub fn query_2d(world: &World, point: Vec2, layers: ZoneLayerMask) -> Result<ZoneQuery2D<'static>, ZoneError> {
        let snapshot: ZoneSnapshot2D = crate::snapshot::snapshot_2d(world);
        snapshot.query(point, layers)
    }

    /// Evaluates a 3D point query against the latest committed 3D zone snapshot.
    #[cfg(feature = "dimension-3d")]
    pub fn query_3d(world: &World, point: Vec3, layers: ZoneLayerMask) -> Result<ZoneQuery3D<'static>, ZoneError> {
        let snapshot: ZoneSnapshot3D = crate::snapshot::snapshot_3d(world);
        snapshot.query(point, layers)
    }

    /// Convenience 2D query plus single-type resolution against a prebound override type.
    #[cfg(feature = "dimension-2d")]
    pub fn evaluate_2d<T>(
        world: &World,
        point: Vec2,
        layers: ZoneLayerMask,
        binding: &ZoneType<T>,
        base: T,
    ) -> Result<T, ZoneError> {
        Self::query_2d(world, point, layers)?.resolve(binding, base, None)
    }

    /// Convenience 3D query plus single-type resolution against a prebound override type.
    #[cfg(feature = "dimension-3d")]
    pub fn evaluate_3d<T>(
        world: &World,
        point: Vec3,
        layers: ZoneLayerMask,
        binding: &ZoneType<T>,
        base: T,
    ) -> Result<T, ZoneError> {
        Self::query_3d(world, point, layers)?.resolve(binding, base, None)
    }
}
