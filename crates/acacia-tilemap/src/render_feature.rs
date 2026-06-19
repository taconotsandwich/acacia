//! `TilemapRenderFeature` — the render-graph integration point for the
//! tilemap subsystem.
//!
//! Registered into the active `RenderPipeline` resource by
//! [`TilemapRenderPlugin`](crate::render_plugin::TilemapRenderPlugin). The
//! feature declares its produced slot (`hdr` color attachment, shared with
//! the sprite path so 2D draws composite cleanly) and adds a
//! `tilemap_forward` pass to the render graph.
//!
//! The pass walks the [`TilemapPreparedFrame`] in painter's order (it was
//! pre-sorted by `prepare_tilemap_frame_system`), uploads a per-draw info
//! uniform + visible-tile storage buffer for each tilemap, binds the
//! corresponding atlas texture, and issues `draw(0..6 * visible_cells)`
//! against the storage-buffer-backed pipeline. View uniform binding
//! (`group 0`) reuses [`acacia_sprite::SpriteViewBuffer`] so a single
//! camera populates the view matrix for both sprite and tilemap draws.

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_sprite::{active_camera2d_background, active_camera2d_clear_color, SpriteViewBuffer};
use bytemuck::cast_slice;

use crate::frame_prep::TilemapPreparedFrame;
use crate::render_resources::TilemapRenderResources;

/// Stable id used by the render pipeline registry. Matches the `acacia::*`
/// namespace convention established by [`acacia_sprite::SpriteRenderFeature`].
pub const TILEMAP_FEATURE_ID: &str = "acacia::tilemap";

/// 2D tilemap render feature. Mirrors [`acacia_sprite::SpriteRenderFeature`]'s
/// configurable target so a 2D-only pipeline can render directly to the
/// swapchain.
pub struct TilemapRenderFeature {
    /// Graph resource the `tilemap_forward` pass writes its color attachment
    /// into. Defaults to the swapchain (`FRAME_TARGET_GRAPH_OUTPUT`); set to
    /// `"hdr"` (via [`Self::with_target`]) for 3D-mixed pipelines.
    pub target: std::borrow::Cow<'static, str>,
}

impl Default for TilemapRenderFeature {
    fn default() -> Self {
        Self {
            target: acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        }
    }
}

impl TilemapRenderFeature {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }
}

impl RenderFeature for TilemapRenderFeature {
    fn id(&self) -> &'static str {
        TILEMAP_FEATURE_ID
    }

    fn name(&self) -> &str {
        "Tilemap Renderer"
    }

    fn description(&self) -> &str {
        "Collects visible tiles per Tilemap component and renders them via a \
         storage-buffer-backed pass"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.to_string())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let format = if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            world
                .get_resource::<acacia_render::FrameTarget>()
                .map(|ft| ft.format)
                .unwrap_or_else(|| {
                    world
                        .get_resource::<RenderTargetSettings>()
                        .copied()
                        .unwrap_or_default()
                        .hdr_format
                })
        } else {
            world
                .get_resource::<RenderTargetSettings>()
                .copied()
                .unwrap_or_default()
                .hdr_format
        };

        // 2D-only pipelines (target = swapchain) drive the graph clear color
        // from the active `Camera2D.background_color`. The authored color is
        // sRGB; convert to linear when the attachment is sRGB so wgpu's store
        // gamma encoding reproduces the exact authored values. Idempotent with
        // the same call in `SpriteRenderFeature::build()` — they read the same
        // camera. In 3D-mixed pipelines (`with_target("hdr")`) the 3D camera
        // path owns the clear color, so we leave `color_clear` untouched.
        if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            if format.is_srgb() {
                if let Some(color) = active_camera2d_clear_color(world) {
                    graph.set_clear_color(color);
                }
            } else if let Some(bg) = active_camera2d_background(world) {
                graph.set_clear_color(wgpu::Color {
                    r: bg[0] as f64,
                    g: bg[1] as f64,
                    b: bg[2] as f64,
                    a: bg[3] as f64,
                });
            }
        }

        let target: &str = &self.target;

        graph.add_pass("tilemap_forward", |b| {
            b.write_color(target, format);
            b.set_execute_with_world(|ctx, world, res| {
                let Some(resources) = world.get_resource::<TilemapRenderResources>() else {
                    return;
                };
                let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
                    return;
                };
                let Some(prepared) = world.get_resource::<TilemapPreparedFrame>() else {
                    return;
                };
                if prepared.tilemaps.is_empty() {
                    return;
                }

                let device = res.gpu.device();
                let queue = res.gpu.queue();
                let pass = ctx.wgpu_pass();

                pass.set_pipeline(&resources.pipeline);
                pass.set_bind_group(0, &view.bind_group, &[]);

                for collected in &prepared.tilemaps {
                    let cell_count = collected.tile_buffer.len();
                    if cell_count == 0 {
                        continue;
                    }
                    let Some(atlas_handle) = collected.atlas_texture else {
                        continue;
                    };
                    let Ok(atlas_view) = res.textures.view(atlas_handle) else {
                        continue;
                    };

                    // Per-draw info uniform buffer.
                    let info_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("acacia.tilemap.info_uniform"),
                        size: std::mem::size_of::<crate::frame_prep::TilemapInfo>() as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    queue.write_buffer(&info_buffer, 0, bytemuck::bytes_of(&collected.info));

                    // Per-draw visible-tile storage buffer.
                    let tiles_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("acacia.tilemap.tile_storage"),
                        size: (cell_count * std::mem::size_of::<u32>()) as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    queue.write_buffer(&tiles_buffer, 0, cast_slice(&collected.tile_buffer));

                    // Per-draw per-tile UV lookup table. `tile_uvs` is
                    // guaranteed non-empty by `prepare_tilemap` (padded to a
                    // single zero entry when the tileset has no tile defs).
                    let uv_count = collected.tile_uvs.len().max(1);
                    let tile_uvs_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("acacia.tilemap.tile_uvs_storage"),
                        size: (uv_count * std::mem::size_of::<[f32; 4]>()) as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    queue.write_buffer(&tile_uvs_buffer, 0, cast_slice(&collected.tile_uvs));

                    // Per-draw per-cell grid coord table. Isometric layers
                    // read this to position each quad; orthogonal layers
                    // ignore the buffer but still bind a single-entry pad
                    // (storage buffers can't be zero-sized).
                    let coord_count = collected.cell_coords.len().max(1);
                    let cell_coords_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("acacia.tilemap.cell_coords_storage"),
                        size: (coord_count * std::mem::size_of::<[u32; 2]>()) as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    queue.write_buffer(&cell_coords_buffer, 0, cast_slice(&collected.cell_coords));

                    // Per-draw per-tile quad-geometry table, padded alongside
                    // `tile_uvs` by `prepare_tilemap` (always non-empty).
                    let geom_count = collected.tile_geom.len().max(1);
                    let tile_geom_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("acacia.tilemap.tile_geom_storage"),
                        size: (geom_count * std::mem::size_of::<[f32; 4]>()) as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    queue.write_buffer(&tile_geom_buffer, 0, cast_slice(&collected.tile_geom));

                    let info_tiles_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("acacia.tilemap.info_tiles_bg"),
                        layout: &resources.info_tiles_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: info_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: tiles_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: tile_uvs_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: cell_coords_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: tile_geom_buffer.as_entire_binding(),
                            },
                        ],
                    });
                    let atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("acacia.tilemap.atlas_bg"),
                        layout: &resources.atlas_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(atlas_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&resources.sampler),
                            },
                        ],
                    });

                    pass.set_bind_group(1, &info_tiles_bg, &[]);
                    pass.set_bind_group(2, &atlas_bg, &[]);
                    pass.draw(0..(6 * cell_count as u32), 0..1);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_advertises_acacia_tilemap_id() {
        let feature = TilemapRenderFeature::default();
        assert_eq!(feature.id(), "acacia::tilemap");
    }

    #[test]
    fn feature_defaults_to_swapchain_color_slot() {
        let feature = TilemapRenderFeature::default();
        let slots = feature.produces();
        assert_eq!(slots.len(), 1);
        assert!(
            matches!(&slots[0], PipelineSlot::Color(name) if name == acacia_render::FRAME_TARGET_GRAPH_OUTPUT),
            "default target should be the swapchain so 2D-only projects render without a 3D pipeline"
        );
    }

    #[test]
    fn feature_with_target_overrides_color_slot() {
        let feature = TilemapRenderFeature::with_target("hdr");
        let slots = feature.produces();
        assert!(matches!(&slots[0], PipelineSlot::Color(name) if name == "hdr"));
    }
}
