//! Unified 2D world render feature.
//!
//! Tilemaps and sprites share Acacia's 2D sort-key namespace. This feature
//! consumes both prepared queues and submits one painter-ordered draw stream,
//! so layer/order authored in data decides foreground/background placement
//! instead of the old feature-level tilemap-before-sprite split.

use std::borrow::Cow;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::{TextureHandle, TextureStore};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{FrameTarget, FRAME_TARGET_GRAPH_OUTPUT};
use acacia_render2d::frame_prep::{SpriteInstanceBuffer, SpritePreparedFrame};
use acacia_render2d::render_feature::{SPRITE_COLOR_TARGET, SPRITE_NORMAL_TARGET};
use acacia_render2d::{
    active_camera2d_background, active_camera2d_clear_color, CollectedSprite,
    SpriteRenderResources, SpriteViewBuffer,
};

use crate::frame_prep::TilemapPreparedFrame;
use crate::gpu_frame::TilemapGpuPreparedFrame;
use crate::render_resources::TilemapRenderResources;

pub const RENDER2D_FEATURE_ID: &str = "acacia::render2d";

pub struct Render2DFeature {
    pub target: Cow<'static, str>,
}

impl Default for Render2DFeature {
    fn default() -> Self {
        Self {
            target: FRAME_TARGET_GRAPH_OUTPUT.into(),
        }
    }
}

impl Render2DFeature {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_target(target: impl Into<Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }
}

impl RenderFeature for Render2DFeature {
    fn id(&self) -> &'static str {
        RENDER2D_FEATURE_ID
    }

    fn name(&self) -> &str {
        "2D Renderer"
    }

    fn description(&self) -> &str {
        "Draws tilemaps and sprites in a single 2D painter-ordered pass"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(self.target.to_string()),
            PipelineSlot::Color(SPRITE_NORMAL_TARGET.to_string()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default();
        let format = render2d_target_format(world, &settings, &self.target);

        if self.target == FRAME_TARGET_GRAPH_OUTPUT {
            if format.is_srgb() {
                if let Some(color) = active_camera2d_clear_color(world) {
                    graph.set_clear_color(color);
                }
            } else if let Some(bg) = active_camera2d_background(world) {
                graph.set_clear_color(acacia_gpu::api::Color {
                    r: bg[0] as f64,
                    g: bg[1] as f64,
                    b: bg[2] as f64,
                    a: bg[3] as f64,
                });
            }
        }

        let target: &str = &self.target;
        let lit = self.target == SPRITE_COLOR_TARGET;

        graph.add_pass("render2d_forward", move |b| {
            b.write_color(target, format);
            if lit {
                b.write_color(
                    SPRITE_NORMAL_TARGET,
                    acacia_render2d::pipeline::SPRITE_NORMAL_FORMAT,
                );
            }
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
                    return;
                };

                let tile_resources = world.get_resource::<TilemapRenderResources>();
                let tile_gpu = world.get_resource::<TilemapGpuPreparedFrame>();
                let tile_prepared = world.get_resource::<TilemapPreparedFrame>();
                let sprite_resources = world.get_resource::<SpriteRenderResources>();
                let sprite_prepared = world.get_resource::<SpritePreparedFrame>();
                let sprite_instances = world.get_resource::<SpriteInstanceBuffer>();

                let commands = build_draw_commands(tile_prepared, tile_gpu, sprite_prepared, lit);
                if commands.is_empty() {
                    return;
                }

                let instance_buffer = sprite_instances.and_then(SpriteInstanceBuffer::buffer);
                let pass = ctx.pass();
                for command in commands {
                    match command.kind {
                        Draw2DKind::Tilemap { draw_index } => {
                            let (Some(resources), Some(gpu_frame)) = (tile_resources, tile_gpu)
                            else {
                                continue;
                            };
                            let Some(draw) = gpu_frame.draws().get(draw_index) else {
                                continue;
                            };
                            draw_tilemap(pass, resources, view, draw);
                        }
                        Draw2DKind::SpriteBatch { start, end } => {
                            let (Some(resources), Some(prepared), Some(instance_buffer)) =
                                (sprite_resources, sprite_prepared, instance_buffer)
                            else {
                                continue;
                            };
                            draw_sprite_batch(
                                pass,
                                resources,
                                view,
                                instance_buffer,
                                res.gpu,
                                res.textures,
                                prepared,
                                start,
                                end,
                                lit,
                            );
                        }
                    }
                }
            });
        });
    }
}

fn render2d_target_format(
    world: &World,
    settings: &RenderTargetSettings,
    target: &str,
) -> acacia_gpu::api::TextureFormat {
    if target == FRAME_TARGET_GRAPH_OUTPUT {
        return world
            .get_resource::<FrameTarget>()
            .map(|ft| ft.format)
            .unwrap_or(settings.hdr_format);
    }
    if target == "ldr" {
        return settings.ldr_format;
    }
    settings.hdr_format
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Draw2DCommand {
    sort_key: u64,
    kind: Draw2DKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Draw2DKind {
    Tilemap { draw_index: usize },
    SpriteBatch { start: usize, end: usize },
}

fn build_draw_commands(
    tile_prepared: Option<&TilemapPreparedFrame>,
    tile_gpu: Option<&TilemapGpuPreparedFrame>,
    sprite_prepared: Option<&SpritePreparedFrame>,
    lit: bool,
) -> Vec<Draw2DCommand> {
    let mut tilemaps = Vec::new();
    if let (Some(prepared), Some(gpu_frame)) = (tile_prepared, tile_gpu) {
        for (draw_index, draw) in gpu_frame.draws().iter().enumerate() {
            if let Some(tilemap) = prepared.tilemaps.get(draw.prepared_index) {
                tilemaps.push(Draw2DCommand {
                    sort_key: tilemap.sort_key,
                    kind: Draw2DKind::Tilemap { draw_index },
                });
            }
        }
    }

    let mut sprites = Vec::new();
    if let Some(prepared) = sprite_prepared {
        collect_sprite_batches(&prepared.sprites, lit, &mut sprites);
    }

    merge_draw_commands(&tilemaps, &sprites)
}

fn collect_sprite_batches(
    collected: &[CollectedSprite],
    lit: bool,
    output: &mut Vec<Draw2DCommand>,
) {
    let mut batch_start = 0usize;
    while batch_start < collected.len() {
        let current_atlas = collected[batch_start].atlas_asset;
        let current_normal = collected[batch_start].normal_texture;
        let current_sort_key = collected[batch_start].sort_key;
        let mut batch_end = batch_start + 1;
        while batch_end < collected.len()
            && sprite_matches_batch(&collected[batch_end], current_atlas, current_normal, lit)
            && collected[batch_end].sort_key == current_sort_key
        {
            batch_end += 1;
        }
        output.push(Draw2DCommand {
            sort_key: current_sort_key,
            kind: Draw2DKind::SpriteBatch {
                start: batch_start,
                end: batch_end,
            },
        });
        batch_start = batch_end;
    }
}

fn merge_draw_commands(
    tilemaps: &[Draw2DCommand],
    sprites: &[Draw2DCommand],
) -> Vec<Draw2DCommand> {
    let mut merged = Vec::with_capacity(tilemaps.len() + sprites.len());
    let mut tile_index = 0usize;
    let mut sprite_index = 0usize;
    while tile_index < tilemaps.len() || sprite_index < sprites.len() {
        if sprite_index >= sprites.len()
            || (tile_index < tilemaps.len()
                && tilemaps[tile_index].sort_key <= sprites[sprite_index].sort_key)
        {
            merged.push(tilemaps[tile_index].clone());
            tile_index += 1;
        } else {
            merged.push(sprites[sprite_index].clone());
            sprite_index += 1;
        }
    }
    merged
}

fn sprite_matches_batch(
    sprite: &CollectedSprite,
    atlas_asset: AssetId,
    normal_texture: Option<TextureHandle>,
    lit: bool,
) -> bool {
    sprite.atlas_asset == atlas_asset && (!lit || sprite.normal_texture == normal_texture)
}

fn draw_tilemap(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    resources: &TilemapRenderResources,
    view: &SpriteViewBuffer,
    draw: &crate::gpu_frame::TilemapGpuDraw,
) {
    pass.set_pipeline(&resources.pipeline);
    pass.set_bind_group(0, &view.bind_group, &[]);
    pass.set_bind_group(1, draw.info_tiles_bind_group.as_ref(), &[]);
    pass.set_bind_group(2, draw.atlas_bind_group.as_ref(), &[]);
    pass.draw(0..(6 * draw.cell_count), 0..1);
}

#[allow(clippy::too_many_arguments)]
fn draw_sprite_batch(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    resources: &SpriteRenderResources,
    view: &SpriteViewBuffer,
    instance_buffer: &acacia_gpu::api::Buffer,
    gpu: &acacia_gpu::GpuDevice,
    textures: &TextureStore,
    prepared: &SpritePreparedFrame,
    start: usize,
    end: usize,
    lit: bool,
) {
    let Some(first) = prepared.sprites.get(start) else {
        return;
    };
    let Some(prepared_atlas) = prepared
        .atlases
        .iter()
        .find(|atlas| atlas.asset_id == first.atlas_asset)
    else {
        return;
    };
    let Ok(atlas_view) = textures.view(prepared_atlas.texture) else {
        return;
    };

    let Ok(atlas_bg) = resources.atlas_bind_group(gpu, prepared_atlas.texture, atlas_view) else {
        return;
    };
    pass.set_pipeline(resources.pipeline_for_variant(prepared_atlas.alpha_mode, lit));
    pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
    pass.set_vertex_buffer(1, instance_buffer.slice(..));
    pass.set_index_buffer(
        resources.quad_index_buffer.slice(..),
        acacia_gpu::api::IndexFormat::Uint16,
    );
    pass.set_bind_group(0, &view.bind_group, &[]);
    pass.set_bind_group(1, &atlas_bg, &[]);

    if lit {
        let normal_handle = first
            .normal_texture
            .unwrap_or(resources.default_normal_texture);
        let Ok(normal_view) = textures.view(normal_handle) else {
            return;
        };
        let Ok(normal_bg) = resources.normal_bind_group(gpu, normal_handle, normal_view) else {
            return;
        };
        pass.set_bind_group(2, &normal_bg, &[]);
    }

    pass.draw_indexed(0..6, 0, (start as u32)..(end as u32));
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_render2d::instance::SpriteInstance;
    use acacia_render2d::sprite_asset::AlphaMode;

    fn sprite(sort_key: u64, atlas: AssetId, normal: Option<TextureHandle>) -> CollectedSprite {
        CollectedSprite {
            sort_key,
            instance: SpriteInstance {
                affine2_row0: [0.0; 3],
                affine2_row1: [0.0; 3],
                region_uv: [0; 4],
                pivot: [0; 2],
                color: [0; 4],
                flags_atlas: 0,
            },
            atlas_asset: atlas,
            atlas_texture: None,
            atlas_alpha_mode: AlphaMode::Premultiplied,
            normal_map: None,
            normal_texture: normal,
        }
    }

    #[test]
    fn feature_uses_render2d_id() {
        let feature = Render2DFeature::default();
        assert_eq!(feature.id(), RENDER2D_FEATURE_ID);
    }

    #[test]
    fn sprite_batches_split_by_sort_key_atlas_and_lit_normal() {
        let atlas_a = AssetId::new();
        let atlas_b = AssetId::new();
        let normal = TextureHandle::PLACEHOLDER;
        let sprites = vec![
            sprite(10, atlas_a, None),
            sprite(10, atlas_a, None),
            sprite(12, atlas_b, None),
            sprite(13, atlas_b, Some(normal)),
        ];
        let mut unlit = Vec::new();
        collect_sprite_batches(&sprites, false, &mut unlit);
        assert_eq!(
            unlit
                .iter()
                .map(|cmd| &cmd.kind)
                .collect::<Vec<&Draw2DKind>>(),
            vec![
                &Draw2DKind::SpriteBatch { start: 0, end: 2 },
                &Draw2DKind::SpriteBatch { start: 2, end: 3 },
                &Draw2DKind::SpriteBatch { start: 3, end: 4 },
            ]
        );

        let mut lit = Vec::new();
        collect_sprite_batches(&sprites, true, &mut lit);
        assert_eq!(
            lit.iter()
                .map(|cmd| &cmd.kind)
                .collect::<Vec<&Draw2DKind>>(),
            vec![
                &Draw2DKind::SpriteBatch { start: 0, end: 2 },
                &Draw2DKind::SpriteBatch { start: 2, end: 3 },
                &Draw2DKind::SpriteBatch { start: 3, end: 4 },
            ]
        );
    }

    #[test]
    fn sprite_batches_do_not_cross_tilemap_sort_boundaries() {
        let atlas = AssetId::new();
        let sprites = vec![sprite(10, atlas, None), sprite(30, atlas, None)];
        let mut sprite_commands = Vec::new();
        collect_sprite_batches(&sprites, false, &mut sprite_commands);

        let tilemaps = vec![Draw2DCommand {
            sort_key: 20,
            kind: Draw2DKind::Tilemap { draw_index: 0 },
        }];

        let merged = merge_draw_commands(&tilemaps, &sprite_commands);
        assert_eq!(
            merged.iter().map(|cmd| &cmd.kind).collect::<Vec<_>>(),
            vec![
                &Draw2DKind::SpriteBatch { start: 0, end: 1 },
                &Draw2DKind::Tilemap { draw_index: 0 },
                &Draw2DKind::SpriteBatch { start: 1, end: 2 },
            ]
        );
    }

    #[test]
    fn merge_orders_tilemaps_and_sprite_batches_by_sort_key() {
        let tilemaps = vec![
            Draw2DCommand {
                sort_key: 10,
                kind: Draw2DKind::Tilemap { draw_index: 0 },
            },
            Draw2DCommand {
                sort_key: 30,
                kind: Draw2DKind::Tilemap { draw_index: 1 },
            },
        ];
        let sprites = vec![
            Draw2DCommand {
                sort_key: 20,
                kind: Draw2DKind::SpriteBatch { start: 0, end: 1 },
            },
            Draw2DCommand {
                sort_key: 30,
                kind: Draw2DKind::SpriteBatch { start: 1, end: 2 },
            },
        ];

        let merged = merge_draw_commands(&tilemaps, &sprites);
        assert_eq!(
            merged.iter().map(|cmd| &cmd.kind).collect::<Vec<_>>(),
            vec![
                &Draw2DKind::Tilemap { draw_index: 0 },
                &Draw2DKind::SpriteBatch { start: 0, end: 1 },
                &Draw2DKind::Tilemap { draw_index: 1 },
                &Draw2DKind::SpriteBatch { start: 1, end: 2 },
            ]
        );
    }
}
