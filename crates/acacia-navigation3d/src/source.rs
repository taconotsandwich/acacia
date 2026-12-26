use acacia_ecs::Component;
use glam::Vec3;

#[derive(Clone, Debug, Default, PartialEq, Component)]
pub struct NavMeshSource3D {
    pub surfaces: Vec<SourceSurface3D>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceSurface3D {
    pub vertices: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub area: Option<u8>,
}
