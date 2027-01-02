//! The sprites' part of the World View's debug and startup stats.

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, install_2d_output_counters,
    tally_world_view_asset_handle,
};
use acacia_gpu::{GpuTextureId, TextureStore};
use acacia_loader::AssetServer;
use acacia_render2d::camera_selection::render_2d_view;
use acacia_render2d::{Camera2D, Sprite, SpritePreparedFrame, SpriteRenderer};

/// What the sprite output prepared this frame.
#[derive(Default)]
struct SpriteOutputCounters {
    prepared_atlases: usize,
    prepared_placeholder_atlases: usize,
    prepared_viewable_atlases: usize,
}

impl Resource for SpriteOutputCounters {}

impl SpriteOutputCounters {
    fn apply(&self, stats: &mut ViewportDebugStats) {
        stats.prepared_atlases = self.prepared_atlases;
        stats.prepared_placeholder_atlases = self.prepared_placeholder_atlases;
        stats.prepared_viewable_atlases = self.prepared_viewable_atlases;
    }
}

/// Install after the render plugins: their output preparation must finish
/// before the counters sample the buffers that output will draw.
fn install(app: &mut App) {
    install_2d_output_counters::<SpriteOutputCounters>(app, reset, collect);
}

fn reset(world: &mut World) {
    *world.resource_mut::<SpriteOutputCounters>() = SpriteOutputCounters::default();
}

fn collect(world: &mut World) {
    if render_2d_view(world).is_none() {
        return;
    }
    let output = {
        let Some(frame) = world.get_resource::<SpritePreparedFrame>() else {
            return;
        };
        SpriteOutputCounters {
            prepared_atlases: frame.atlases.len(),
            prepared_placeholder_atlases: frame
                .atlases
                .iter()
                .filter(|atlas| atlas.texture == GpuTextureId::PLACEHOLDER)
                .count(),
            prepared_viewable_atlases: viewable_sprite_atlases(world),
        }
    };
    let mut total = world.resource_mut::<SpriteOutputCounters>();
    total.prepared_atlases += output.prepared_atlases;
    total.prepared_placeholder_atlases += output.prepared_placeholder_atlases;
    total.prepared_viewable_atlases += output.prepared_viewable_atlases;
}

/// The atlases of the prepared sprite frame that the texture store can bind.
fn viewable_sprite_atlases(world: &World) -> usize {
    let (Some(frame), Some(textures)) = (
        world.get_resource::<SpritePreparedFrame>(),
        world.get_resource::<TextureStore>(),
    ) else {
        return 0;
    };
    frame
        .atlases
        .iter()
        .filter(|atlas| textures.view(atlas.texture).is_ok())
        .count()
}

/// Counts the world's 2D cameras and sprites, the sprite render resources and
/// what the sprite output prepared. It runs after the tile stats: the sprite
/// walk is skipped once either finds a viewable atlas.
struct SpriteStats;

impl WorldViewExtension for SpriteStats {
    fn install_counters(&self, app: &mut App) {
        install(app);
    }

    fn debug_stats(&self, world: &World, _status: WorldViewAssetStatus, stats: &mut ViewportDebugStats) {
        world.for_each_instance::<Camera2D>(IncludeInactive, |_, _| {
            stats.cameras_2d += 1;
        });
        world.for_each_instance::<acacia_ecs::WorldTransform2D>(IncludeInactive, |_, _| {
            stats.world_transforms_2d += 1;
        });
        let collected = acacia_render2d::collect_sprites(world);
        stats.collected_sprites = collected.sprites.len();
        stats.sprite_render_resources = world.get_resource::<acacia_render2d::SpriteRenderResources>().is_some();
        stats.sprite_view_buffer = world
            .get_resource::<acacia_render2d::view_uniform::SpriteViewBuffer>()
            .is_some();
        stats.sprite_prepared_frame = world.get_resource::<SpritePreparedFrame>().is_some();
        stats.sprite_instance_buffer = world.get_resource::<acacia_render2d::SpriteInstanceBuffer>().is_some();
        if let Some(frame) = world.get_resource::<SpritePreparedFrame>() {
            stats.prepared_sprites = frame.frame_sprites;
            let source = if frame.sprites.is_empty() {
                &collected.sprites
            } else {
                &frame.sprites
            };
            stats.prepared_alpha_max = source
                .iter()
                .map(|sprite| sprite.instance.color[3])
                .max()
                .unwrap_or_default();
            if let Some(sprite) = source.first() {
                stats.first_sprite_x = sprite.instance.affine2_row0[2];
                stats.first_sprite_y = sprite.instance.affine2_row1[2];
            }
        }
        if let Some(counters) = world.get_resource::<SpriteOutputCounters>() {
            counters.apply(stats);
        }
        let server = world.get_resource::<AssetServer>();
        world.for_each_instance::<SpriteRenderer>(IncludeInactive, |_, renderer| {
            stats.sprite_renderers += 1;
            tally_world_view_asset_handle::<Sprite>(
                server.as_deref(),
                acacia_render2d::engine::sprite_renderer_handle(renderer),
                &mut stats.sprite_catalog_hits,
                &mut stats.sprite_loaded,
            );
        });
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        if stats.startup_assets_settled() {
            return;
        }
        if let Some(counters) = world.get_resource::<SpriteOutputCounters>() {
            stats.prepared_viewable_atlases = counters.prepared_viewable_atlases;
        }
        if stats.startup_atlases_viewable() {
            return;
        }
        if stats.asset_preload_sprites > 0 {
            stats.collected_sprites = acacia_render2d::collect_sprites(world).sprites.len();
        }
    }
}

const SPRITE_STATS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-rendering2d",
    order: 41,
    create: || Box::new(SpriteStats),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SPRITE_STATS);
}
