use super::*;

pub(super) fn apply_transitions_for_terrain(
    world: &mut World,
    terrain_entity: Entity,
    terrain: &Terrain3D,
    source_index: &TerrainStreamingSourceIndex,
) {
    use acacia_ecs::hierarchy::Children;
    let children: Vec<Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(c) => c.0.iter().copied().collect(),
        None => return,
    };

    let tile_world_size = terrain.tile_world_size;
    let world_origin_xz = terrain.world_origin_xz;
    let config = terrain.streaming_config;

    // Collect every pending transition along with the tile's current
    // state and nearest-source distance so we can throttle `BeginLoading`
    // requests below.
    //
    // The tuple is `(entity, current_state, distance, transition)`.
    // The throttle (`max_concurrent_loads`) caps the number of tiles
    // in `Loading` at any one time; we need both the current state
    // (to count tiles that already occupy a load slot) and the
    // distance (to prioritise the nearest `BeginLoading` candidates
    // when the budget is tight).
    let mut pending: Vec<(Entity, TileState, f32, TileTransition)> = Vec::new();
    // Tiles currently in `Loading` whose handle is NOT yet done and
    // whose nearest source has NOT moved past the unload band: those keep
    // their load slot this tick because `evaluate_tile_transition`
    // returned `None` for them.
    let mut loading_kept = 0u32;
    for child in &children {
        let Some(tile) = world.get_component::<TerrainTile>(*child) else {
            continue;
        };
        // Script-created tiles are caller-owned: the source-distance
        // streaming machine never loads, unloads, or otherwise mutates
        // their state. Only `acacia_terrain_release_tile` evicts them.
        if tile.scripted {
            continue;
        }
        let centre = tile_centre_xz(tile.coord, tile_world_size, world_origin_xz);
        let distance = source_index.distance_or_infinity(centre);
        let handle_state = tile
            .tile_data
            .as_ref()
            .map(|h| h.state())
            .unwrap_or(HandleState::NotLoaded);
        match evaluate_tile_transition(tile.state, distance, handle_state, &config) {
            Some(t) => pending.push((*child, tile.state, distance, t)),
            None => {
                if tile.state == TileState::Loading {
                    loading_kept += 1;
                }
            }
        }
    }

    // Throttle: cap newly issued `BeginLoading` transitions so the
    // total number of in-flight loads stays at or below
    // `max_concurrent_loads`. A configured value of `0` is treated
    // as "no throttle" (unbounded concurrency) — matches the
    // memory-budget convention and lets older callers opt out.
    //
    // Tiles in `Loading` this tick that transition to `Loaded` or
    // `Unloaded` free their slot before we issue new loads, so the
    // count we measure (`loading_kept`) is post-promote / post-cancel.
    if config.max_concurrent_loads > 0 {
        let budget = config.max_concurrent_loads.saturating_sub(loading_kept) as usize;

        // Collect indices of `BeginLoading` entries so we can sort
        // them by distance (nearest first) without disturbing the
        // ordering of the other transition kinds.
        let mut begin_indices: Vec<usize> = pending
            .iter()
            .enumerate()
            .filter_map(|(i, (_, _, _, t))| {
                if matches!(t, TileTransition::BeginLoading) {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        // Ascending distance: the closest candidate loads first.
        begin_indices.sort_by(|&a, &b| {
            pending[a]
                .2
                .partial_cmp(&pending[b].2)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // Drop everything past the budget — those tiles stay
        // `Unloaded` this tick and will be re-evaluated next tick.
        let to_drop: std::collections::HashSet<usize> =
            begin_indices.into_iter().skip(budget).collect();
        if !to_drop.is_empty() {
            let mut keep = Vec::with_capacity(pending.len() - to_drop.len());
            for (i, entry) in pending.into_iter().enumerate() {
                if !to_drop.contains(&i) {
                    keep.push(entry);
                }
            }
            pending = keep;
        }
    }

    for (entity, _current_state, _distance, transition) in pending {
        apply_transition(world, entity, transition, &terrain.terrain_data);
    }

    // Refresh every tile's `target_mip` from the nearest-source distance so
    // the upload system has fresh data to make per-tick mip choices.
    // The work is small (a multiply + a few compares per tile) and
    // mirrors the distance computations we already do above; doing
    // it here keeps the hot path in one place rather than duplicating
    // the lookup in the upload system.
    for child in &children {
        let Some(tile) = world
            .get_component::<TerrainTile>(*child)
            .map(|tile| tile.clone())
        else {
            continue;
        };
        // Script-created tiles keep the mip the script uploaded; the
        // source-distance mip staircase does not apply to caller-owned
        // content (it has no precomputed mip chain to fall back to).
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

fn apply_transition(
    world: &mut World,
    entity: Entity,
    transition: TileTransition,
    parent_handle: &Handle<TerrainData>,
) {
    let Some(tile) = world
        .get_component::<TerrainTile>(entity)
        .map(|tile| tile.clone())
    else {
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
            let mut next = tile;
            assert!(next.state.can_transition_to(TileState::Unloaded));
            next.state = TileState::Unloaded;
            next.tile_data = None;
            next
        }
    };
    world.add_component(entity, next);
}

/// Produce a [`Handle<TileData>`] for a `Unloaded → Loading`
/// transition.
///
/// Resolution order:
/// 1. If `asset_server` is present, the parent terrain asset is
///    loaded, AND the parent declares a non-empty `tile_path_prefix`,
///    call [`AssetServer::load_key`] with the per-tile asset key. The
///    asset server returns a coalesced handle the runtime will
///    resolve asynchronously; subsequent `Unloaded → Loading`
///    transitions for the same tile path hit the same handle.
/// 2. Without a catalog-backed key, create an unmanaged [`Handle::new`]
///    that direct-data callers can populate with `set_loaded`.
///
/// On `load_key` failure (the asset server cannot find the catalog
/// entry, etc.), this function returns a handle in `Failed` state —
/// `evaluate_tile_transition` will see that on the next tick and
/// route the tile back to `Unloaded`. The `AssetServer` itself
/// coalesces subsequent `load_key` calls for the same key, so
/// repeated `BeginLoading` cycles do NOT re-issue disk I/O — they
/// hit the cached `Failed` handle.
fn begin_tile_load(
    parent_handle: &Handle<TerrainData>,
    coord: UVec2,
    asset_server: Option<&AssetServer>,
) -> Handle<TileData> {
    let server = asset_server;
    let parent = parent_handle.get();
    let asset_key = parent.as_ref().and_then(|p| p.tile_asset_key(coord));

    if let (Some(server), Some(key)) = (server, asset_key) {
        match server.load_key::<TileData>(&key) {
            Ok(handle) => {
                // `load_key` returned a coalesced handle. It may
                // already be in `Failed` state (a previous tick
                // attempted the same key and the loader rejected the
                // bytes). The state machine handles that on the next
                // tick — see `evaluate_tile_transition`'s `Loading`
                // branch — and the `AssetServer` does not re-issue
                // I/O when the handle is cached. Return as-is.
                return handle;
            }
            Err(err) => {
                tracing::warn!(
                    "terrain streaming: failed to load tile {:?} via key {:?}: {}",
                    coord,
                    key,
                    err,
                );
                let handle = Handle::<TileData>::new(acacia_core::AssetId::new());
                handle.set_loading();
                handle.set_failed(std::sync::Arc::new(err));
                return handle;
            }
        }
    }

    // Unmanaged direct-data path. The handle's `AssetId` is unique per
    // call, so the same tile never accidentally shares state across
    // load cycles.
    let id = acacia_core::AssetId::new();
    let handle = Handle::<TileData>::new(id);
    handle.set_loading();
    handle
}
