//! Editor camera streaming source lifecycle, terrain asset readiness counts,
//! and targeted live refresh of changed or removed terrain assets.

use acacia_core::engine::ToGlam;
use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::{AssetId, AssetState, Entity};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::{Active, IncludeInactive, World, WorldTransform3D};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, WorldViewImportStore, WorldViewInfo,
    WorldViewSurface, collect_world_view_asset_ids, preload_world_view_assets,
};
use acacia_loader::{ArtifactReader, AssetLoader, Handle, LoadContext};
use acacia_render3d::ExclusiveCamera3D;
use acacia_terrain::engine::terrain3d::{
    terrain_data_tile_id, terrain_data_tile_world_size, terrain_data_tiles, terrain_gpu_storage_tile_uploaded,
    terrain_tile_data_set_coord,
};
use acacia_terrain::{
    Terrain3D, TerrainData, TerrainDataLoader, TerrainGpuReleaseQueue, TerrainGpuStorage, TerrainRenderResources,
    TerrainStreamingSource, TerrainTile, TerrainTileDataLoader, TileState, nearest_source_xz_distance,
};
use glam::{UVec2, Vec3};

#[derive(Default)]
struct Terrain3dAssets {
    editor_camera: Option<Entity>,
}

impl Terrain3dAssets {
    fn detach_editor_source(&mut self, world: &mut World) {
        let Some(previous) = self.editor_camera.take() else {
            return;
        };
        if world.is_alive(previous) && world.get_component::<TerrainStreamingSource>(previous).is_some() {
            world.remove_component::<TerrainStreamingSource>(previous);
        }
    }
}

impl WorldViewExtension for Terrain3dAssets {
    fn before_update(&mut self, world: &mut World, info: WorldViewInfo) {
        match info.surface {
            WorldViewSurface::Editor => {
                let camera = world.get_resource::<ExclusiveCamera3D>().map(|exclusive| exclusive.0);
                if self.editor_camera != camera {
                    self.detach_editor_source(world);
                }
                if let Some(camera) = camera
                    && world.is_alive(camera)
                {
                    if world.get_component::<TerrainStreamingSource>(camera).is_none() {
                        world.add_component(camera, TerrainStreamingSource::default());
                    }
                    self.editor_camera = Some(camera);
                }
            }
            WorldViewSurface::Runtime => {
                self.detach_editor_source(world);
            }
        }
    }

    fn preload_assets(&self, world: &World) {
        preload_world_view_assets::<TerrainData>(
            world,
            collect_world_view_asset_ids::<Terrain3D>(world, |terrain| terrain.terrain_data().id()),
        );
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let terrain_data_ids = collect_world_view_asset_ids::<Terrain3D>(world, |terrain| terrain.terrain_data().id());
        let mut status = WorldViewAssetStatus {
            tile_data: terrain_data_ids.len(),
            ..Default::default()
        };
        status.count_handles_or_missing::<TerrainData>(world, &terrain_data_ids);

        let sources = active_streaming_sources(world);
        let gpu_uploads_active = world.get_resource::<TerrainRenderResources>().is_some();

        world.for_each_instance::<Terrain3D>(Active, |terrain_entity, terrain| {
            let Some(data) = terrain.terrain_data_handle().get() else {
                return;
            };
            let load_distance = terrain.streaming_config().load_distance;
            let tile_world_size = terrain_data_tile_world_size(&data);
            let world_origin_xz = terrain.world_origin_xz();
            let listed_tiles = terrain_data_tiles(&data);

            let children = world.get_component::<Children>(terrain_entity);
            let mut has_tile_children = false;
            if let Some(children) = children {
                for &child in &children.0 {
                    let Some(tile) = world.get_component::<TerrainTile>(child) else {
                        continue;
                    };
                    has_tile_children = true;
                    match tile.state {
                        TileState::Unloaded => {
                            if !tile.scripted
                                && terrain_data_tile_id(&data, tile.coord).is_some()
                                && tile_within_load_distance(
                                    tile.coord,
                                    tile_world_size,
                                    world_origin_xz.to_glam(),
                                    &sources,
                                    load_distance,
                                )
                            {
                                status.loading += 1;
                            }
                        }
                        TileState::Loading => match tile.tile_data.as_ref().map(Handle::state) {
                            Some(AssetState::Failed) => status.failed += 1,
                            Some(AssetState::Missing) => status.missing += 1,
                            _ => status.loading += 1,
                        },
                        TileState::Loaded => {
                            status.loading += 1;
                        }
                        TileState::Active => {
                            if gpu_uploads_active && let Some(tile_data) = tile.tile_data.as_ref().and_then(Handle::get)
                            {
                                let uploaded =
                                    world
                                        .get_component::<TerrainGpuStorage>(terrain_entity)
                                        .is_some_and(|storage| {
                                            storage.is_allocated()
                                                && terrain_gpu_storage_tile_uploaded(&storage, tile.coord, &tile_data)
                                        });
                                if !uploaded {
                                    status.loading += 1;
                                }
                            }
                        }
                    }
                }
            }

            if !has_tile_children
                && !sources.is_empty()
                && listed_tiles.keys().any(|&coord| {
                    tile_within_load_distance(
                        UVec2::from_array(coord),
                        tile_world_size,
                        world_origin_xz.to_glam(),
                        &sources,
                        load_distance,
                    )
                })
            {
                status.loading += 1;
            }
        });

        status
    }

    fn refresh_assets(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        changed: &HashSet<AssetId>,
        removed: &HashSet<AssetId>,
        error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) {
        if changed.is_empty() && removed.is_empty() {
            return;
        }
        let artifacts = store.artifacts(error, removed);

        refresh_terrain_data_handles(world, changed, removed, &artifacts);
        refresh_terrain_tile_handles(world, changed, removed, &artifacts);
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

fn active_streaming_sources(world: &World) -> Vec<Vec3> {
    let mut sources = Vec::new();
    world.query_each::<(&TerrainStreamingSource, &WorldTransform3D), Active, ()>(|(_, transform)| {
        if transform.position().is_finite() {
            sources.push(transform.position().to_glam());
        }
    });
    sources
}

fn tile_within_load_distance(
    coord: UVec2,
    tile_world_size: f32,
    world_origin_xz: glam::Vec2,
    sources: &[Vec3],
    load_distance: f32,
) -> bool {
    if sources.is_empty() || !tile_world_size.is_finite() || tile_world_size <= 0.0 {
        return false;
    }
    let half = tile_world_size * 0.5;
    let centre = (
        world_origin_xz.x + coord.x as f32 * tile_world_size + half,
        world_origin_xz.y + coord.y as f32 * tile_world_size + half,
    );
    nearest_source_xz_distance(sources, centre).is_some_and(|distance| distance <= load_distance)
}

fn refresh_terrain_data_handles(
    world: &mut World,
    changed: &HashSet<AssetId>,
    removed: &HashSet<AssetId>,
    artifacts: &dyn ArtifactReader,
) {
    let mut affected = Vec::new();
    world.for_each_instance::<Terrain3D>(IncludeInactive, |entity, terrain| {
        let id = terrain.terrain_data().id();
        if id != AssetId::NIL && (changed.contains(&id) || removed.contains(&id)) {
            affected.push((entity, id, terrain.terrain_data_handle().clone()));
        }
    });
    for (entity, id, handle) in affected {
        if removed.contains(&id) {
            acacia_loader::engine::handle_set_missing(&handle);
            continue;
        }
        let Some(bytes) = artifacts.read(id) else {
            acacia_loader::engine::handle_set_missing(&handle);
            continue;
        };
        let mut ctx = LoadContext::new(id);
        let decoded = match TerrainDataLoader.load(&bytes, &mut ctx) {
            Ok(data) => data,
            Err(err) => {
                artifacts.undecodable(id, err.to_string());
                continue;
            }
        };
        if !reload_handle_in_place(&handle, decoded.clone())
            && let Some(mut terrain) = world.get_component_mut::<Terrain3D>(entity)
        {
            terrain.set_terrain_data_handle(Handle::from_loaded(id, Arc::new(decoded)));
        }
    }
}

fn refresh_terrain_tile_handles(
    world: &mut World,
    changed: &HashSet<AssetId>,
    removed: &HashSet<AssetId>,
    artifacts: &dyn ArtifactReader,
) {
    let mut to_reload = Vec::new();
    let mut to_remove = Vec::new();
    world.for_each_instance::<TerrainTile>(IncludeInactive, |entity, tile| {
        if tile.scripted {
            return;
        }
        let Some(handle) = tile.tile_data.as_ref() else {
            return;
        };
        let id = handle.id();
        if id == AssetId::NIL {
            return;
        }
        if removed.contains(&id) {
            let parent = world.get_component::<Parent>(entity).map(|parent| parent.0);
            to_remove.push((entity, parent, tile.coord, tile.state));
        } else if changed.contains(&id) {
            to_reload.push((entity, id, tile.coord, handle.clone()));
        }
    });

    for (entity, parent, coord, previous_state) in to_remove {
        if let Some(mut tile) = world.get_component_mut::<TerrainTile>(entity) {
            tile.state = TileState::Unloaded;
            tile.tile_data = None;
            tile.dirty_region = None;
            tile.pending_collider_rebuild = false;
        }
        if matches!(previous_state, TileState::Loaded | TileState::Active)
            && let Some(parent) = parent
            && let Some(mut queue) = world.get_resource_mut::<TerrainGpuReleaseQueue>()
        {
            queue.enqueue(parent, coord);
        }
    }

    for (entity, id, coord, handle) in to_reload {
        let Some(bytes) = artifacts.read(id) else {
            continue;
        };
        let mut ctx = LoadContext::new(id);
        let mut decoded = match TerrainTileDataLoader.load(&bytes, &mut ctx) {
            Ok(data) => data,
            Err(err) => {
                artifacts.undecodable(id, err.to_string());
                continue;
            }
        };
        terrain_tile_data_set_coord(&mut decoded, coord);
        if !reload_handle_in_place(&handle, decoded.clone())
            && let Some(mut tile) = world.get_component_mut::<TerrainTile>(entity)
        {
            tile.tile_data = Some(Handle::from_loaded(id, Arc::new(decoded)));
        }
    }
}

fn reload_handle_in_place<T: acacia_core::Asset + Clone>(handle: &Handle<T>, asset: T) -> bool {
    if acacia_loader::engine::handle_reload_with(handle, asset.clone()) {
        return true;
    }
    if handle.state() == AssetState::NotLoaded {
        acacia_loader::engine::handle_set_loading(handle);
    }
    acacia_loader::engine::handle_set_loaded(handle, asset)
}

const TERRAIN3D_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: crate::PACKAGE,
    order: 35,
    create: || Box::new(Terrain3dAssets::default()),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TERRAIN3D_ASSETS);
}
