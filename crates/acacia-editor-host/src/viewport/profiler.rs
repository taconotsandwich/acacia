use crate::viewport_contract::ViewportDebugStats;
use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_ecs::IncludeInactive;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_gpu::TextureStore;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_loader::AssetServer;

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "profiler/outputs.rs"]
mod outputs;

#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(super) fn install_output_counters(app: &mut acacia_app::App) {
    outputs::install(app);
}

fn collect_debug_stats(
    world: &acacia_ecs::World,
    asset_status: WorldViewAssetStatus,
) -> ViewportDebugStats {
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    let server = world.get_resource::<AssetServer>();
    let mut global_transforms_2d = 0;
    world.for_each_instance::<acacia_ecs::GlobalTransform2D>(IncludeInactive, |_, _| {
        global_transforms_2d += 1;
    });
    #[cfg_attr(not(feature = "editor-package-acacia-rendering2d"), allow(unused_mut))]
    let mut stats = ViewportDebugStats {
        global_transforms_2d,
        fullscreen_pipeline: world
            .get_resource::<acacia_post::FullscreenPipelineRes>()
            .is_some(),
        asset_preload_sprites: asset_status.sprites,
        asset_preload_anim_clips: asset_status.anim_clips,
        asset_preload_tilesets: asset_status.tilesets,
        asset_preload_tile_data: asset_status.tile_data,
        asset_loading: asset_status.loading,
        asset_failed: asset_status.failed,
        asset_missing: asset_status.missing,
        readback_pending: false,
        completed_readbacks: 0,
        ..Default::default()
    };
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    {
        world.for_each_instance::<acacia_render2d::Camera2D>(IncludeInactive, |_, _| {
            stats.cameras_2d += 1;
        });
        stats.collected_sprites = acacia_render2d::collect_sprites(world).sprites.len();
        stats.sprite_render_resources = world
            .get_resource::<acacia_render2d::SpriteRenderResources>()
            .is_some();
        stats.sprite_view_buffer = world
            .get_resource::<acacia_render2d::view_uniform::SpriteViewBuffer>()
            .is_some();
        stats.sprite_prepared_frame = world
            .get_resource::<acacia_render2d::SpritePreparedFrame>()
            .is_some();
        stats.sprite_instance_buffer = world
            .get_resource::<acacia_render2d::SpriteInstanceBuffer>()
            .is_some();
        #[cfg(feature = "editor-package-acacia-tilemap")]
        {
            stats.tilemap_render_resources = world
                .get_resource::<acacia_tilemap::TilemapRenderResources>()
                .is_some();
        }
    }
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    {
        if let Some(frame) = world.get_resource::<acacia_render2d::SpritePreparedFrame>() {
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
        if let Some(counters) = world.get_resource::<outputs::OutputCounters>() {
            counters.apply(&mut stats);
        }

        world.for_each_instance::<acacia_render2d::SpriteRenderer>(
            IncludeInactive,
            |_, renderer| {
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
                        .and_then(|server| server.get_handle::<acacia_render2d::Sprite>(id))
                        .and_then(|handle| handle.get())
                        .is_some();
                if loaded {
                    stats.sprite_loaded += 1;
                }
            },
        );

        #[cfg(feature = "editor-package-acacia-tilemap")]
        {
            world.for_each_instance::<acacia_tilemap::Tilemap2D>(IncludeInactive, |_, tilemap| {
                stats.tilemaps += 1;
                let tileset_id = tilemap.tileset().id();
                if server
                    .as_ref()
                    .is_some_and(|server| server.has_catalog_entry(tileset_id))
                {
                    stats.tile_catalog_hits += 1;
                }
                let loaded = tilemap.tileset().get().is_some()
                    || server
                        .as_ref()
                        .and_then(|server| server.get_handle::<acacia_tilemap::Tileset>(tileset_id))
                        .and_then(|handle| handle.get())
                        .is_some();
                if loaded {
                    stats.tile_loaded += 1;
                }
            });
        }
    }
    stats
}

fn collect_startup_stats(
    #[cfg_attr(
        not(feature = "editor-package-acacia-rendering2d"),
        allow(unused_variables)
    )]
    world: &acacia_ecs::World,
    status: WorldViewAssetStatus,
) -> ViewportDebugStats {
    #[cfg_attr(not(feature = "editor-package-acacia-rendering2d"), allow(unused_mut))]
    let mut stats = ViewportDebugStats {
        asset_preload_sprites: status.sprites,
        asset_preload_tilesets: status.tilesets,
        asset_loading: status.loading,
        asset_failed: status.failed,
        asset_missing: status.missing,
        ..Default::default()
    };
    let settled = stats.asset_loading > 0
        || stats.asset_failed > 0
        || stats.asset_missing > 0
        || (stats.asset_preload_sprites == 0 && stats.asset_preload_tilesets == 0);
    if settled {
        return stats;
    }
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    {
        if let Some(counters) = world.get_resource::<outputs::OutputCounters>() {
            stats.prepared_viewable_atlases = counters.prepared_viewable_atlases;
            #[cfg(feature = "editor-package-acacia-tilemap")]
            {
                stats.prepared_tile_viewable_atlases = counters.prepared_tile_viewable_atlases;
            }
        }
        if stats.prepared_viewable_atlases > 0 || stats.prepared_tile_viewable_atlases > 0 {
            return stats;
        }
        if stats.asset_preload_sprites > 0 {
            stats.collected_sprites = acacia_render2d::collect_sprites(world).sprites.len();
        }
        #[cfg(feature = "editor-package-acacia-tilemap")]
        if stats.asset_preload_tilesets > 0 {
            world.for_each_instance::<acacia_tilemap::Tilemap2D>(IncludeInactive, |_, _| {
                stats.tilemaps += 1;
            });
        }
    }
    stats
}

/// The atlases of the prepared sprite frame that the texture store can bind.
#[cfg(feature = "editor-package-acacia-rendering2d")]
fn viewable_sprite_atlases(world: &acacia_ecs::World) -> usize {
    let (Some(frame), Some(textures)) = (
        world.get_resource::<acacia_render2d::SpritePreparedFrame>(),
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

/// The tilemap atlases of the prepared tile frame that the texture store can
/// bind.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap"
))]
fn viewable_tile_atlases(world: &acacia_ecs::World) -> usize {
    let (Some(frame), Some(textures)) = (
        world.get_resource::<acacia_tilemap::TilemapPreparedFrame>(),
        world.get_resource::<TextureStore>(),
    ) else {
        return 0;
    };
    frame
        .tilemaps
        .iter()
        .filter_map(|tilemap| tilemap.atlas_texture)
        .filter(|texture| textures.view(*texture).is_ok())
        .count()
}

struct StatsExtension;

impl WorldViewExtension for StatsExtension {
    fn install_counters(&self, app: &mut acacia_app::App) {
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        install_output_counters(app);
        #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
        let _ = app;
    }
    fn debug_stats(
        &self,
        world: &acacia_ecs::World,
        status: WorldViewAssetStatus,
        stats: &mut ViewportDebugStats,
    ) {
        *stats = collect_debug_stats(world, status);
    }

    fn startup_stats(&self, world: &acacia_ecs::World, stats: &mut ViewportDebugStats) {
        let status = super::assets::viewport_asset_status(world);
        *stats = collect_startup_stats(world, status);
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static STATS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-editor",
    order: 40,
    create: || Box::new(StatsExtension),
};
