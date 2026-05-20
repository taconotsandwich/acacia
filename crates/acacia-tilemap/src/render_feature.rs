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
use acacia_sprite::SpriteViewBuffer;
use bytemuck::cast_slice;

use crate::frame_prep::TilemapPreparedFrame;
use crate::render_resources::TilemapRenderResources;

/// Stable id used by the render pipeline registry. Matches the `acacia::*`
/// namespace convention established by [`acacia_sprite::SpriteRenderFeature`].
pub const TILEMAP_FEATURE_ID: &str = "acacia::tilemap";

pub struct TilemapRenderFeature;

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
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .hdr_format;

        graph.add_pass("tilemap_forward", |b| {
            b.write_color("hdr", hdr_format);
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

                    // Per-draw info uniform buffer (48 bytes).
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
        let feature = TilemapRenderFeature;
        assert_eq!(feature.id(), "acacia::tilemap");
    }

    #[test]
    fn feature_produces_hdr_color_slot() {
        let feature = TilemapRenderFeature;
        let slots = feature.produces();
        assert_eq!(slots.len(), 1);
        assert!(matches!(&slots[0], PipelineSlot::Color(name) if name == "hdr"));
    }
}
