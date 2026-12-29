//! Light clusters a test binds by hand: one cluster over the whole target
//! and depth range.

use super::*;
use geometry::SIZE;

/// The params and packed cluster/index buffer of one cluster listing some of
/// the fixture's lights.
pub struct Clusters {
    params: api::Buffer,
    clusters: api::Buffer,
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
            acacia_rhi::BufferUsages::UNIFORM,
        );
        let mut words = Vec::with_capacity(4 + lights.len());
        words.extend_from_slice(&[4, count, 0, 0]);
        words.extend_from_slice(lights);
        let clusters = buffer("test_light_clusters", &words, acacia_rhi::BufferUsages::STORAGE);
        Self { params, clusters }
    }

    /// The fixture's lights, clustered by these buffers.
    pub fn sources<'a>(&'a self, fixture: &'a Fixture) -> LightingSources<'a> {
        LightingSources {
            clusters: Some([&self.params, &self.clusters]),
            ..fixture.light_sources()
        }
    }
}
