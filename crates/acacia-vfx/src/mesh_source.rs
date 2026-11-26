use std::collections::{HashMap, hash_map::Entry};

use acacia_core::{AssetId, Resource};
use acacia_ecs::world::World;
use acacia_loader::AssetServer;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::geometry::VfxGeometryVertex;

/// One mesh triangle in the spawn kernel's six-vec4 storage layout.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct MeshTriangleGpu {
    /// Vertex 0 and the cumulative area through this triangle.
    pub p0_area: [f32; 4],
    /// Vertex 1.
    pub p1: [f32; 4],
    /// Vertex 2.
    pub p2: [f32; 4],
    /// Vertex 0 normal.
    pub n0: [f32; 4],
    /// Vertex 1 normal.
    pub n1: [f32; 4],
    /// Vertex 2 normal.
    pub n2: [f32; 4],
}

pub const MESH_TRIANGLE_GPU_STRIDE: u64 = std::mem::size_of::<MeshTriangleGpu>() as u64;

const _: () = assert!(MESH_TRIANGLE_GPU_STRIDE == 96);

/// Surface data shared by CPU sampling and the GPU spawn upload.
pub trait SurfaceSamples: std::fmt::Debug + Send + Sync {
    /// Sample a position and normal from three uniform draws in `[0, 1)`.
    fn sample(&self, draws: [f32; 3]) -> (Vec3, Vec3);

    /// Pack the same surface for the GPU sampler.
    fn gpu_triangles(&self) -> Vec<MeshTriangleGpu>;
}

/// Mesh asset access installed by the dimension that owns meshes.
#[derive(Clone, Copy)]
pub struct VfxMeshSource {
    pub geometry: fn(&World, AssetId, &mut Vec<VfxGeometryVertex>, &mut Vec<u32>) -> bool,
    pub samples: fn(&AssetServer, AssetId) -> Option<Box<dyn SurfaceSamples>>,
}

impl Resource for VfxMeshSource {}

/// Built surfaces, cached once per loaded mesh across both backends.
#[derive(Debug, Default)]
pub struct MeshSampleDataCache {
    entries: HashMap<AssetId, Box<dyn SurfaceSamples>>,
}

impl Resource for MeshSampleDataCache {}

impl MeshSampleDataCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_or_build(
        &mut self,
        server: &AssetServer,
        mesh_id: AssetId,
        source: &VfxMeshSource,
    ) -> Option<&dyn SurfaceSamples> {
        if let Entry::Vacant(entry) = self.entries.entry(mesh_id) {
            entry.insert((source.samples)(server, mesh_id)?);
        }
        self.entries.get(&mesh_id).map(Box::as_ref)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(test)]
    pub fn contains(&self, mesh_id: AssetId) -> bool {
        self.entries.contains_key(&mesh_id)
    }
}

pub(crate) fn resolve_mesh_geometry(
    world: &World,
    mesh: AssetId,
    vertices: &mut Vec<VfxGeometryVertex>,
    indices: &mut Vec<u32>,
) -> bool {
    vertices.clear();
    indices.clear();
    world
        .get_resource::<VfxMeshSource>()
        .is_some_and(|source| (source.geometry)(world, mesh, vertices, indices))
}

#[cfg(test)]
#[path = "tests/mesh_source.rs"]
mod tests;
