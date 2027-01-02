use acacia_ecs::Component;
use acacia_navigation::area::NavAreaId;
use glam::Vec2;

#[derive(Clone, Debug, Default, PartialEq, Component)]
pub struct NavMeshSource2D {
    pub outlines: Vec<SourceOutline>,
    pub obstructions: Vec<Vec<Vec2>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceOutline {
    pub points: Vec<Vec2>,
    pub area: NavAreaId,
}
