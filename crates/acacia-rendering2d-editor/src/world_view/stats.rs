//! The sprites' part of the World View's debug and startup stats.

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::{IncludeInactive, Phase, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_gpu::{TextureHandle, TextureStore};
use acacia_loader::AssetServer;
use acacia_render::RenderOutputPreparers;
use acacia_render2d::camera_selection::render2d_view;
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
    app.add_resource(SpriteOutputCounters::default());
    app.add_exclusive_system(Phase::PreRender, reset);
    let mut preparers = app
        .world
        .remove_resource::<RenderOutputPreparers>()
        .unwrap_or_default();
    preparers.register(&["acacia::sprites", "acacia::world_sprites"], collect);
    app.world.insert_resource(preparers);
}

fn reset(world: &mut World) {
    *world.resource_mut::<SpriteOutputCounters>() = SpriteOutputCounters::default();
}

fn collect(world: &mut World) {
    if render2d_view(world).is_none() {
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
                .filter(|atlas| atlas.texture == TextureHandle::PLACEHOLDER)
                .count(),
            prepared_viewable_atlases: viewable_sprite_atlases(world),
        }
    };
    let total = world.resource_mut::<SpriteOutputCounters>();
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

    fn debug_stats(
        &self,
        world: &World,
        _status: WorldViewAssetStatus,
        stats: &mut ViewportDebugStats,
    ) {
        world.for_each_instance::<Camera2D>(IncludeInactive, |_, _| {
            stats.cameras_2d += 1;
        });
        world.for_each_instance::<acacia_ecs::GlobalTransform2D>(IncludeInactive, |_, _| {
            stats.global_transforms_2d += 1;
        });
        stats.collected_sprites = acacia_render2d::collect_sprites(world).sprites.len();
        stats.sprite_render_resources = world
            .get_resource::<acacia_render2d::SpriteRenderResources>()
            .is_some();
        stats.sprite_view_buffer = world
            .get_resource::<acacia_render2d::view_uniform::SpriteViewBuffer>()
            .is_some();
        stats.sprite_prepared_frame = world.get_resource::<SpritePreparedFrame>().is_some();
        stats.sprite_instance_buffer = world
            .get_resource::<acacia_render2d::SpriteInstanceBuffer>()
            .is_some();
        if let Some(frame) = world.get_resource::<SpritePreparedFrame>() {
            stats.prepared_sprites = frame.frame_sprites;
            stats.prepared_alpha_max = frame
                .sprites
                .iter()
                .map(|sprite| sprite.instance.color[3])
                .max()
                .unwrap_or_default();
            if let Some(sprite) = frame.sprites.first() {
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
            let id = renderer.sprite.id();
            if server
                .as_ref()
                .is_some_and(|server| server.has_catalog_entry(id))
            {
                stats.sprite_catalog_hits += 1;
            }
            let loaded = renderer.sprite.get().is_some()
                || server
                    .as_ref()
                    .and_then(|server| server.get_handle::<Sprite>(id))
                    .and_then(|handle| handle.get())
                    .is_some();
            if loaded {
                stats.sprite_loaded += 1;
            }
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
