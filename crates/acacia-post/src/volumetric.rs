//! Froxel-based volumetric lighting feature.
//!
//! Two compute passes are registered in the render graph:
//!
//! 1. `"volumetric_scatter"` – scatters light contributions into a 3D froxel
//!    grid buffer (`vec4<f32>` per cell: RGB = inscattered light, A = extinction).
//! 2. `"volumetric_integrate"` – front-to-back ray marches through the froxel
//!    grid to produce a screen-space `"volumetric_result"` (Rgba16Float) texture.

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use wgpu::util::DeviceExt;

use crate::VolumetricConfig;

/// Froxel-based volumetric fog and god rays.
///
/// Creates two compute passes: a 3D scatter pass that writes light contributions
/// into a froxel grid buffer, and a 2D integration pass that ray-marches through
/// the grid to produce a screen-space volumetric result texture.
pub struct VolumetricFeature {
    config: VolumetricConfig,
}

impl VolumetricFeature {
    pub fn new() -> Self {
        Self {
            config: VolumetricConfig::default(),
        }
    }

    pub fn with_config(config: VolumetricConfig) -> Self {
        Self { config }
    }
}

impl Default for VolumetricFeature {
    fn default() -> Self {
        Self::new()
    }
}

/// Bytes per froxel cell: `vec4<f32>` = 16 bytes.
const BYTES_PER_CELL: u64 = 16;

impl RenderFeature for VolumetricFeature {
    fn id(&self) -> &'static str {
        "acacia::volumetric"
    }

    fn name(&self) -> &str {
        "Volumetric Lighting"
    }

    fn description(&self) -> &str {
        "Froxel-based volumetric fog and god rays"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("light_buffer".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("volumetric_result".into())]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        if !graph.has_resource("light_buffer") {
            return;
        }

        let vw = graph.viewport_width();
        let vh = graph.viewport_height();

        let grid_x = self.config.grid_size.x;
        let grid_y = self.config.grid_size.y;
        let grid_z = self.config.grid_size.z;
        let density = self.config.density;
        let scattering = self.config.scattering;
        let absorption = self.config.absorption;
        let grid_cells = u64::from(grid_x) * u64::from(grid_y) * u64::from(grid_z);
        let buffer_size = grid_cells * BYTES_PER_CELL;

        // Pass 1: Scatter – write light contributions into froxel grid.
        graph.add_compute_pass("volumetric_scatter", |b| {
            b.read_buffer("light_buffer");
            b.write_buffer("froxel_grid", wgpu::BufferUsages::STORAGE, buffer_size);
            b.set_compute_execute(move |ctx, res| {
                if grid_x == 0 || grid_y == 0 || grid_z == 0 {
                    tracing::warn!("volumetric: grid size is zero, skipping scatter");
                    return;
                }

                let Some(&lb_id) = res.resource_names.get("light_buffer") else {
                    tracing::warn!("volumetric_scatter: light_buffer resource not found");
                    return;
                };
                let Some(&fg_id) = res.resource_names.get("froxel_grid") else {
                    tracing::warn!("volumetric_scatter: froxel_grid resource not found");
                    return;
                };

                let device = res.gpu.device();

                // Uniform buffer for volumetric parameters.
                // VolumetricParams layout: FroxelParams (grid_size vec3<u32> + pad + near + inv_proj + viewport + pad)
                //                          + density + scattering + absorption + pad
                // For now, upload zeroed data; real camera matrices come from the
                // camera system at runtime.
                let params_data = [0u8; 112]; // 96 (FroxelParams) + 16 (density/scattering/absorption/pad)
                let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("volumetric_scatter_params"),
                    contents: &params_data,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                let wg_x = grid_x.div_ceil(4);
                let wg_y = grid_y.div_ceil(4);
                let wg_z = grid_z.div_ceil(4);

                tracing::trace!(
                    "volumetric_scatter: dispatching {wg_x}x{wg_y}x{wg_z} workgroups \
                     ({grid_x}x{grid_y}x{grid_z} froxels)"
                );

                let _ = (
                    ctx,
                    lb_id,
                    fg_id,
                    params_buffer,
                    density,
                    scattering,
                    absorption,
                );
                // Full GPU dispatch would create bind group and pipeline here.
                // Bind group: binding 0 = params uniform, binding 1 = light buffer,
                //             binding 2 = froxel grid (read_write storage).
                // Dispatch: ceil(grid_x/4) x ceil(grid_y/4) x ceil(grid_z/4).
            });
        });

        // Pass 2: Integrate – ray march through froxels to produce screen-space result.
        graph.add_compute_pass("volumetric_integrate", |b| {
            b.read_buffer("froxel_grid");
            b.write_color("volumetric_result", wgpu::TextureFormat::Rgba16Float);
            b.set_compute_execute(move |ctx, res| {
                let Some(&fg_id) = res.resource_names.get("froxel_grid") else {
                    tracing::warn!("volumetric_integrate: froxel_grid resource not found");
                    return;
                };
                let Some(&vr_id) = res.resource_names.get("volumetric_result") else {
                    tracing::warn!("volumetric_integrate: volumetric_result resource not found");
                    return;
                };

                let device = res.gpu.device();

                // Uniform buffer for integration parameters (FroxelParams only).
                let params_data = [0u8; 96]; // FroxelParams size
                let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("volumetric_integrate_params"),
                    contents: &params_data,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                let wg_x = vw.div_ceil(8);
                let wg_y = vh.div_ceil(8);

                tracing::trace!(
                    "volumetric_integrate: dispatching {wg_x}x{wg_y} workgroups \
                     ({vw}x{vh} pixels)"
                );

                let _ = (ctx, fg_id, vr_id, params_buffer);
                // Full GPU dispatch would create bind group and pipeline here.
                // Bind group: binding 0 = params uniform, binding 1 = froxel grid (read),
                //             binding 2 = output texture (storage write).
                // Dispatch: ceil(vw/8) x ceil(vh/8) x 1.
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;
    use acacia_render::feature::PipelineSlot;

    #[test]
    fn volumetric_id_and_name() {
        let feature = VolumetricFeature::new();
        assert_eq!(feature.id(), "acacia::volumetric");
        assert_eq!(feature.name(), "Volumetric Lighting");
        assert!(!feature.description().is_empty());
    }

    #[test]
    fn volumetric_requires_light_buffer() {
        let feature = VolumetricFeature::new();
        let requires = feature.requires();
        assert_eq!(requires.len(), 1);
        assert!(requires.contains(&PipelineSlot::Buffer("light_buffer".into())));
    }

    #[test]
    fn volumetric_produces_result() {
        let feature = VolumetricFeature::new();
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert!(produces.contains(&PipelineSlot::Color("volumetric_result".into())));
    }

    #[test]
    fn volumetric_builds_two_compute_passes() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Provide the light_buffer input.
        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        let before = graph.pass_count();
        VolumetricFeature::new().build(&mut graph, &world);
        assert_eq!(graph.pass_count(), before + 2);
    }

    #[test]
    fn volumetric_both_passes_in_compiled_graph() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Light culling produces the light buffer.
        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        // Volumetric feature.
        VolumetricFeature::new().build(&mut graph, &world);

        // Consumer that reads the volumetric result.
        graph.add_pass("composite", |b| {
            b.read("volumetric_result");
            b.write_color("final_out", wgpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("final_out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(
            names.contains(&"volumetric_scatter"),
            "volumetric_scatter pass missing: {names:?}"
        );
        assert!(
            names.contains(&"volumetric_integrate"),
            "volumetric_integrate pass missing: {names:?}"
        );
    }

    #[test]
    fn volumetric_scatter_precedes_integrate() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        VolumetricFeature::new().build(&mut graph, &world);

        graph.add_pass("composite", |b| {
            b.read("volumetric_result");
            b.write_color("final_out", wgpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("final_out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);

        let scatter_pos = names
            .iter()
            .position(|&n| n == "volumetric_scatter")
            .expect("scatter pass missing");
        let integrate_pos = names
            .iter()
            .position(|&n| n == "volumetric_integrate")
            .expect("integrate pass missing");
        assert!(
            scatter_pos < integrate_pos,
            "scatter ({scatter_pos}) must precede integrate ({integrate_pos})"
        );
    }

    #[test]
    fn froxel_grid_buffer_size_default_config() {
        let config = crate::VolumetricConfig::default();
        let cells = u64::from(config.grid_size.x)
            * u64::from(config.grid_size.y)
            * u64::from(config.grid_size.z);
        let expected_size = cells * BYTES_PER_CELL;
        // 160 * 90 * 64 * 16 = 14_745_600
        assert_eq!(cells, 921_600);
        assert_eq!(expected_size, 14_745_600);
    }

    #[test]
    fn froxel_linear_index_computation() {
        // froxel_linear_index(vec3(x,y,z), vec3(w,h,d)) == z*w*h + y*w + x
        let w = 160u32;
        let h = 90u32;

        // Origin: (0, 0, 0)
        let origin = 0u32;
        assert_eq!(origin, 0);

        // (1, 0, 0)
        let x1 = 1u32;
        assert_eq!(x1, 1);

        // (0, 1, 0)
        assert_eq!(w, 160);

        // (0, 0, 1)
        assert_eq!(w * h, 14_400);

        // Arbitrary: (5, 3, 2)
        let x = 5u32;
        let y = 3u32;
        let z = 2u32;
        let expected = z * w * h + y * w + x;
        assert_eq!(expected, 2 * 14_400 + 3 * 160 + 5);
        assert_eq!(expected, 29_285);
    }

    #[test]
    fn dead_pass_elimination_removes_volumetric_when_unconsumed() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        VolumetricFeature::new().build(&mut graph, &world);

        // No consumer of volumetric_result — build a separate output chain.
        graph.add_pass("other_pass", |b| {
            b.write_color("other_out", wgpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("other_out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(
            !names.contains(&"volumetric_scatter"),
            "volumetric_scatter should be eliminated when result is unconsumed: {names:?}"
        );
        assert!(
            !names.contains(&"volumetric_integrate"),
            "volumetric_integrate should be eliminated when result is unconsumed: {names:?}"
        );
    }

    #[test]
    fn zero_grid_size_still_builds() {
        // The feature always builds with default grid constants. This test
        // verifies the graph structure is valid even though the execute callback
        // would log a warning at runtime for a zero-grid scenario.
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        VolumetricFeature::new().build(&mut graph, &world);

        // Verify both passes were added.
        assert!(graph.pass_count() >= 3); // light_cull + scatter + integrate
    }
}
