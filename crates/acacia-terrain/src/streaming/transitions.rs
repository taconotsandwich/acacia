use super::*;

pub(super) fn apply_transitions_for_terrain(
    world: &mut World,
    terrain_entity: Entity,
    terrain: &Terrain3D,
    source_index: &TerrainStreamingSourceIndex,
) {
    reconcile_tiles_with_terrain_data(world, terrain_entity, terrain);

    use acacia_ecs::hierarchy::Children;
    let children: Vec<Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(c) => c.0.iter().copied().collect(),
        None => return,
    };

    let tile_world_size = terrain.tile_world_size;
    let world_origin_xz = terrain.world_origin_xz;
    let config = terrain.streaming_config;
    let server_present = world.get_resource::<AssetServer>().is_some();
    let terrain_data = terrain.terrain_data.get();

    // Collect every pending transition along with the tile's current
    // state and nearest-source distance so we can throttle `BeginLoading`
    // requests below.
    let mut pending: Vec<(Entity, TileState, f32, TileTransition)> = Vec::new();
    let mut loading_kept = 0u32;
    let mut mismatched_loads: Vec<(UVec2, Arc<TerrainTileData>)> = Vec::new();

    for child in &children {
        let Some(tile) = world.get_component::<TerrainTile>(*child) else {
            continue;
        };
        // Script-created tiles are caller-owned: streaming never loads,
        // unloads, or otherwise mutates their state.
        if tile.scripted {
            continue;
        }
        // When backed by an AssetServer, an unlisted cell is intentionally
        // empty (sparse or procedural terrain): stay Unloaded, issue no load,
        // and log nothing.
        if server_present
            && tile.state == TileState::Unloaded
            && terrain_data
                .as_ref()
                .and_then(|data| data.tile_asset_id(tile.coord))
                .is_none()
        {
            continue;
        }

        let centre = tile_centre_xz(tile.coord, tile_world_size, world_origin_xz);
        let distance = source_index.distance_or_infinity(centre);
        let handle_state = tile
            .tile_data
            .as_ref()
            .map(|h| h.state())
            .unwrap_or(AssetState::NotLoaded);

        if tile.state == TileState::Loading
            && handle_state == AssetState::Loaded
            && let Some(data) = terrain_data.as_deref()
            && let Some(tile_data) = tile.tile_data.as_ref().and_then(|h| h.get())
            && !tile_matches_terrain_data(&tile_data, data)
        {
            mismatched_loads.push((tile.coord, tile_data));
            if distance > config.unload_distance() {
                pending.push((*child, tile.state, distance, TileTransition::Unload));
            }
            continue;
        }

        match evaluate_tile_transition(tile.state, distance, handle_state, &config) {
            Some(t) => pending.push((*child, tile.state, distance, t)),
            None => {
                // Only active in-flight loads occupy a `max_concurrent_loads`
                // slot; latched Failed/Missing tiles must not starve healthy tiles.
                if tile.state == TileState::Loading && !matches!(handle_state, AssetState::Failed | AssetState::Missing)
                {
                    loading_kept += 1;
                }
            }
        }
    }

    for (coord, tile_data) in mismatched_loads {
        warn_once_tile_mismatch(world, terrain_entity, coord, tile_data, terrain_data.as_deref());
    }

    let budget = config.max_concurrent_loads.saturating_sub(loading_kept) as usize;
    let mut begin_indices: Vec<usize> = pending
        .iter()
        .enumerate()
        .filter_map(|(i, (_, _, _, t))| matches!(t, TileTransition::BeginLoading).then_some(i))
        .collect();
    begin_indices.sort_by(|&a, &b| {
        pending[a]
            .2
            .partial_cmp(&pending[b].2)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let to_drop: std::collections::HashSet<usize> = begin_indices.into_iter().skip(budget).collect();
    if !to_drop.is_empty() {
        let mut keep = Vec::with_capacity(pending.len() - to_drop.len());
        for (i, entry) in pending.into_iter().enumerate() {
            if !to_drop.contains(&i) {
                keep.push(entry);
            }
        }
        pending = keep;
    }

    for (entity, _current_state, _distance, transition) in pending {
        apply_transition(world, terrain_entity, entity, transition, &terrain.terrain_data);
    }

    for child in &children {
        let Some(tile) = world.get_component::<TerrainTile>(*child).map(|tile| tile.clone()) else {
            continue;
        };
        if tile.scripted {
            continue;
        }
        let centre = tile_centre_xz(tile.coord, tile_world_size, world_origin_xz);
        let distance = source_index.distance_or_infinity(centre);
        let new_target = config.target_mip_for_distance(distance);
        if tile.target_mip != new_target {
            let mut updated = tile;
            updated.target_mip = new_target;
            world.add_component(*child, updated);
        }
    }
}

/// Reconcile existing tile children against the current [`TerrainData`] when
/// running with an [`AssetServer`]:
///
/// - Script-created tiles are NEVER evicted or removed; if `TerrainData` now
///   lists an authored tile at the same coordinate, log ONE warning and keep
///   the script's tile until released.
/// - Non-scripted tiles outside a shrunken `grid_size` are despawned.
/// - Non-scripted tiles whose loaded handle `AssetId` no longer matches
///   `TerrainData::tile_asset_id(coord)` are evicted to `Unloaded` (and their
///   GPU slot queued for release) so the new id streams cleanly.
/// - Non-scripted resident tiles whose payload no longer matches a reloaded
///   `TerrainData`'s resolution/format are demoted to `Loading` (retaining the
///   handle so a reimported matching tile recovers in place).
fn reconcile_tiles_with_terrain_data(world: &mut World, terrain_entity: Entity, terrain: &Terrain3D) {
    if world.get_resource::<AssetServer>().is_none() {
        return;
    }
    let Some(data) = terrain.terrain_data.get() else {
        return;
    };
    use acacia_ecs::hierarchy::Children;
    let children: Vec<Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(c) => c.0.iter().copied().collect(),
        None => return,
    };

    let mut to_despawn: Vec<(Entity, UVec2)> = Vec::new();
    let mut to_evict: Vec<(Entity, UVec2)> = Vec::new();
    let mut to_demote_mismatch: Vec<(Entity, UVec2, Arc<TerrainTileData>)> = Vec::new();
    let mut script_conflicts: Vec<(UVec2, AssetId)> = Vec::new();
    let mut cleared_script_conflicts: Vec<UVec2> = Vec::new();
    let mut cleared_mismatches: Vec<UVec2> = Vec::new();

    for child in children {
        let Some(tile) = world.get_component::<TerrainTile>(child) else {
            continue;
        };
        if tile.scripted {
            if let Some(listed_id) = data.tile_asset_id(tile.coord) {
                script_conflicts.push((tile.coord, listed_id));
            } else {
                cleared_script_conflicts.push(tile.coord);
            }
            continue;
        }
        cleared_script_conflicts.push(tile.coord);

        if tile.coord.x >= data.grid_size.x || tile.coord.y >= data.grid_size.y {
            to_despawn.push((child, tile.coord));
            continue;
        }
        if let Some(handle) = tile.tile_data.as_ref() {
            let listed = data.tile_asset_id(tile.coord);
            if listed != Some(handle.id()) {
                to_evict.push((child, tile.coord));
            } else if let Some(tile_data) = handle.get() {
                if !tile_matches_terrain_data(&tile_data, &data) {
                    if tile.state != TileState::Loading {
                        to_demote_mismatch.push((child, tile.coord, tile_data));
                    }
                } else {
                    cleared_mismatches.push(tile.coord);
                }
            }
        } else {
            cleared_mismatches.push(tile.coord);
        }
    }

    let has_stale_diag = world.get_resource::<TerrainStreamingDiagnostics>().is_some_and(|diag| {
        cleared_script_conflicts
            .iter()
            .any(|coord| diag.script_conflicts.contains_key(&(terrain_entity, *coord)))
            || cleared_mismatches
                .iter()
                .any(|coord| diag.tile_mismatches.contains_key(&(terrain_entity, *coord)))
    });
    if has_stale_diag && let Some(mut diag) = world.get_resource_mut::<TerrainStreamingDiagnostics>() {
        let diag = &mut *diag;
        for coord in cleared_script_conflicts {
            diag.script_conflicts.remove(&(terrain_entity, coord));
        }
        for coord in cleared_mismatches {
            diag.tile_mismatches.remove(&(terrain_entity, coord));
        }
    }

    for (coord, listed_id) in script_conflicts {
        warn_once_script_conflict(world, terrain_entity, coord, listed_id);
    }

    for (child, coord) in to_despawn {
        enqueue_gpu_release(world, terrain_entity, coord);
        if let Some(mut diag) = world.get_resource_mut::<TerrainStreamingDiagnostics>() {
            diag.tile_mismatches.remove(&(terrain_entity, coord));
        }
        world.remove_parent(child);
        world.despawn(child);
    }

    for (child, coord) in to_evict {
        if let Some(mut tile) = world.get_component::<TerrainTile>(child).map(|t| t.clone()) {
            let was_resident = tile.state != TileState::Unloaded;
            tile.state = TileState::Unloaded;
            tile.tile_data = None;
            tile.dirty_region = None;
            tile.pending_collider_rebuild = false;
            world.add_component(child, tile);
            if was_resident {
                enqueue_gpu_release(world, terrain_entity, coord);
            }
        }
        if let Some(mut diag) = world.get_resource_mut::<TerrainStreamingDiagnostics>() {
            diag.tile_mismatches.remove(&(terrain_entity, coord));
        }
    }

    for (child, coord, tile_data) in to_demote_mismatch {
        warn_once_tile_mismatch(world, terrain_entity, coord, tile_data, Some(&data));
        if let Some(mut tile) = world.get_component::<TerrainTile>(child).map(|t| t.clone()) {
            tile.state = TileState::Loading;
            tile.dirty_region = None;
            tile.pending_collider_rebuild = false;
            world.add_component(child, tile);
            enqueue_gpu_release(world, terrain_entity, coord);
        }
    }
}

fn tile_matches_terrain_data(tile: &TerrainTileData, data: &TerrainData) -> bool {
    tile.heightmap.len() == data.heightmap_blob_len()
        && tile.hole_mask.resolution() == data.heightmap_resolution
        && tile
            .splatmaps
            .iter()
            .all(|splat| splat.len() == data.splatmap_blob_len())
}

fn ensure_diagnostics(world: &mut World) {
    if world.get_resource::<TerrainStreamingDiagnostics>().is_none() {
        world.insert_resource(TerrainStreamingDiagnostics::default());
    }
}

fn warn_once_script_conflict(world: &mut World, terrain_entity: Entity, coord: UVec2, listed_id: AssetId) {
    let key = (terrain_entity, coord);
    if world
        .get_resource::<TerrainStreamingDiagnostics>()
        .is_some_and(|diag| diag.script_conflicts.get(&key) == Some(&listed_id))
    {
        return;
    }
    ensure_diagnostics(world);
    world
        .resource_mut::<TerrainStreamingDiagnostics>()
        .script_conflicts
        .insert(key, listed_id);
    tracing::warn!(
        coord_x = coord.x,
        coord_y = coord.y,
        tile_id = %listed_id,
        "TerrainData lists tile {listed_id} at ({}, {}), keeping existing script-created tile until released",
        coord.x,
        coord.y,
    );
}

fn warn_once_tile_mismatch(
    world: &mut World,
    terrain_entity: Entity,
    coord: UVec2,
    tile_data: Arc<TerrainTileData>,
    terrain_data: Option<&TerrainData>,
) {
    let key = (terrain_entity, coord);
    if world.get_resource::<TerrainStreamingDiagnostics>().is_some_and(|diag| {
        diag.tile_mismatches
            .get(&key)
            .is_some_and(|prev| Arc::ptr_eq(prev, &tile_data))
    }) {
        return;
    }
    ensure_diagnostics(world);
    world
        .resource_mut::<TerrainStreamingDiagnostics>()
        .tile_mismatches
        .insert(key, Arc::clone(&tile_data));
    let expected_res = terrain_data.map_or(0, |d| d.heightmap_resolution);
    let expected_len = terrain_data.map_or(0, TerrainData::heightmap_blob_len);
    tracing::warn!(
        coord_x = coord.x,
        coord_y = coord.y,
        tile_resolution = tile_data.hole_mask.resolution(),
        expected_resolution = expected_res,
        tile_heightmap_bytes = tile_data.heightmap.len(),
        expected_heightmap_bytes = expected_len,
        "terrain tile at ({}, {}) does not match TerrainData resolution/format; waiting for matching tile reimport",
        coord.x,
        coord.y,
    );
}

fn enqueue_gpu_release(world: &mut World, terrain_entity: Entity, coord: UVec2) {
    if let Some(mut queue) = world.get_resource_mut::<TerrainGpuReleaseQueue>() {
        queue.enqueue(terrain_entity, coord);
    }
}

fn apply_transition(
    world: &mut World,
    terrain_entity: Entity,
    entity: Entity,
    transition: TileTransition,
    parent_handle: &Handle<TerrainData>,
) {
    let Some(tile) = world.get_component::<TerrainTile>(entity).map(|tile| tile.clone()) else {
        return;
    };
    let next = match transition {
        TileTransition::BeginLoading => {
            assert_eq!(tile.state, TileState::Unloaded);
            let handle = {
                let asset_server = world.get_resource::<AssetServer>();
                begin_tile_load(parent_handle, tile.coord, asset_server.as_deref())
            };
            let mut next = tile;
            next.state = TileState::Loading;
            next.tile_data = Some(handle);
            next
        }
        TileTransition::Promote(to) => {
            let mut next = tile;
            assert!(
                next.state.can_transition_to(to),
                "illegal promotion {:?} -> {:?}",
                next.state,
                to,
            );
            next.state = to;
            next
        }
        TileTransition::Unload => {
            let coord = tile.coord;
            let was_resident = matches!(tile.state, TileState::Loaded | TileState::Active);
            let mut next = tile;
            assert!(next.state.can_transition_to(TileState::Unloaded));
            next.state = TileState::Unloaded;
            next.tile_data = None;
            if was_resident {
                enqueue_gpu_release(world, terrain_entity, coord);
            }
            if let Some(mut diag) = world.get_resource_mut::<TerrainStreamingDiagnostics>() {
                diag.tile_mismatches.remove(&(terrain_entity, coord));
            }
            next
        }
    };
    world.add_component(entity, next);
}

/// Produce a [`Handle<TerrainTileData>`] for a `Unloaded → Loading`
/// transition.
///
/// Resolution order:
/// 1. If `asset_server` is present, the parent terrain asset is loaded,
///    and the parent lists an `AssetId` for `coord`, call
///    [`AssetServer::load`] with that id.
/// 2. Without an [`AssetServer`], create an unmanaged [`Handle::new`]
///    for serverless direct-data test fixtures.
fn begin_tile_load(
    parent_handle: &Handle<TerrainData>,
    coord: UVec2,
    asset_server: Option<&AssetServer>,
) -> Handle<TerrainTileData> {
    let parent = parent_handle.get();
    let asset_id = parent.as_ref().and_then(|p| p.tile_asset_id(coord));

    if let (Some(server), Some(tile_id)) = (asset_server, asset_id) {
        return server.load::<TerrainTileData>(tile_id);
    }

    let id = acacia_core::AssetId::new();
    let handle = Handle::<TerrainTileData>::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    handle
}
