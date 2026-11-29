//! Light clusters a test binds by hand: one cluster over the whole target
//! and depth range.

use super::*;
use geometry::SIZE;

/// The params, clusters and light indices of one cluster listing some of
/// the fixture's lights.
pub struct Clusters {
    params: api::Buffer,
    clusters: api::Buffer,
    indices: api::Buffer,
}

impl Clusters {
    /// One cluster listing the lights at `lights`.
    pub fn listing(gpu: &GpuDevice, lights: &[u32]) -> Self {
        let buffer = |label, words: &[u32], usage| {
            gpu.create_buffer_init(&api::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(words),
                usage,
            })
            .unwrap()
        };
        let count = lights.len() as u32;
        let params = buffer(
            "test_light_cluster_params",
            &[
                SIZE,
                1,
                1,
                1,
                count.max(1),
                count,
                SIZE,
                SIZE,
                0.1f32.to_bits(),
                100.0f32.to_bits(),
                0,
                0,
            ],
            api::BufferUsages::UNIFORM,
        );
        let clusters = buffer(
            "test_light_clusters",
            &[0, count, 0, 0],
            api::BufferUsages::STORAGE,
        );
        let indices = if lights.is_empty() { &[0][..] } else { lights };
        let indices = buffer(
            "test_light_cluster_indices",
            indices,
            api::BufferUsages::STORAGE,
        );
        Self {
            params,
            clusters,
            indices,
        }
    }

    /// The fixture's lights, clustered by these buffers.
    pub fn sources<'a>(&'a self, fixture: &'a Fixture) -> LightingSources<'a> {
        LightingSources {
            clusters: Some([&self.params, &self.clusters, &self.indices]),
            ..fixture.light_sources()
        }
    }
}
