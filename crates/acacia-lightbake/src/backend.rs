//! How the integrator traces rays. It hands a backend whole batches of rays
//! so a GPU or hardware ray-tracing backend can trace them in one dispatch.

use glam::Vec3;

use crate::bvh::Bvh;
use crate::scene::BakeScene;

/// A ray that hits surfaces at distances in `(0, t_max)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    /// Unit length.
    pub direction: Vec3,
    pub t_max: f32,
}

/// Where a ray first meets a triangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Distance along the ray.
    pub t: f32,
    /// The triangle's index in the scene, in the order its meshes added it.
    pub triangle: u32,
    /// Barycentric weight of the triangle's second vertex.
    pub u: f32,
    /// Barycentric weight of the triangle's third vertex.
    pub v: f32,
}

/// Traces batches of rays against one [`BakeScene`]'s triangles, from both
/// sides of every triangle.
pub trait TraceBackend: Sync {
    /// Write the closest hit of `rays[i]` to `hits[i]`, `None` on a miss.
    /// Both slices have the same length.
    fn closest_hits(&self, rays: &[Ray], hits: &mut [Option<Hit>]);

    /// Write whether anything blocks `rays[i]` to `occluded[i]`. Both slices
    /// have the same length.
    fn occluded(&self, rays: &[Ray], occluded: &mut [bool]);
}

/// Traces on the CPU through the crate's own bounding volume hierarchy.
#[derive(Debug, Clone)]
pub struct CpuBackend {
    bvh: Bvh,
}

impl CpuBackend {
    pub fn new(scene: &BakeScene) -> Self {
        Self {
            bvh: Bvh::build(scene.triangles()),
        }
    }
}

impl TraceBackend for CpuBackend {
    fn closest_hits(&self, rays: &[Ray], hits: &mut [Option<Hit>]) {
        assert_eq!(rays.len(), hits.len(), "one hit slot per ray");
        for (ray, hit) in rays.iter().zip(hits) {
            *hit = self.bvh.closest_hit(ray);
        }
    }

    fn occluded(&self, rays: &[Ray], occluded: &mut [bool]) {
        assert_eq!(rays.len(), occluded.len(), "one result per ray");
        for (ray, blocked) in rays.iter().zip(occluded) {
            *blocked = self.bvh.occluded(ray);
        }
    }
}
