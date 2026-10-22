use acacia_ecs::{Resource, World};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZonePoint {
    #[cfg(feature = "dimension-2d")]
    Point2D(glam::Vec2),
    #[cfg(feature = "dimension-3d")]
    Point3D(glam::Vec3),
}

/// The camera's zone query, installed before output preparers and features.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentRenderZones {
    pub point: ZonePoint,
    pub layers: u32,
}

impl Resource for CurrentRenderZones {}

impl CurrentRenderZones {
    /// `base` with every zone on this query's layers that reaches its point
    /// blended in. A build with neither dimension has no point to evaluate
    /// at, so no query exists there and the features that call this need
    /// no dimension of their own.
    #[cfg_attr(
        not(any(feature = "dimension-2d", feature = "dimension-3d")),
        allow(unused_variables)
    )]
    pub fn evaluate<T: acacia_zone::ZoneOverride>(&self, world: &World, base: T) -> T {
        match self.point {
            #[cfg(feature = "dimension-2d")]
            ZonePoint::Point2D(point) => {
                acacia_zone::Zones::evaluate_2d(world, point, self.layers, base)
            }
            #[cfg(feature = "dimension-3d")]
            ZonePoint::Point3D(point) => {
                acacia_zone::Zones::evaluate(world, point, self.layers, base)
            }
        }
    }
}

pub(crate) fn set_output_zones(world: &mut World, point: Option<ZonePoint>, layers: u32) {
    match point {
        Some(point) => world.insert_resource(CurrentRenderZones { point, layers }),
        None => {
            world.remove_resource::<CurrentRenderZones>();
        }
    }
}
