use acacia_ecs::hierarchy::Children;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_terrain::authoring::{
    BrushFalloff, BrushShape, FlattenTool, HoleAction, HoleTool, LowerTool, PaintTool, RaiseTool, SmoothTool,
    TerrainBrush, TerrainTool,
};
use acacia_terrain::{MAX_LAYERS, Terrain3D, TerrainData, TerrainTile, TerrainTileData, TexelRect, TileState};
use glam::{UVec2, Vec3};

// ---------------------------------------------------------------------------
// Authoring (write-side) FFI
// ---------------------------------------------------------------------------

/// Set the absolute terrain height inside the brush footprint. Wraps
/// the [`RaiseTool`] / [`LowerTool`] pair: the function computes the
/// per-vertex delta required to drive each affected sample to
/// `target_height` and dispatches a single full-strength flatten
/// stroke targeting that height. Matches the C# signature
/// `SetHeight(Vector2 worldPos, float brushRadius, float
/// targetHeight, float falloff)`.
///
/// Returns [`StatusCode::Ok`] on success. Other status codes:
/// `EntityDead` (entity is dead or has no `Terrain3D`),
/// `InvalidArgument` (non-finite parameters or `TerrainData` not
/// loaded), `InternalError` (no world pointer set or the asset
/// reload races a concurrent loader).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_editor_set_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    target_height: f32,
    falloff: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !world_x.is_finite()
            || !world_z.is_finite()
            || !brush_radius.is_finite()
            || brush_radius <= 0.0
            || !target_height.is_finite()
            || !falloff.is_finite()
            || falloff < 0.0
        {
            set_last_error("non-finite or non-positive editor parameter");
            return StatusCode::InvalidArgument;
        }
        let brush = build_brush(brush_radius, falloff, 1.0);
        apply_tool_to_overlapping_tiles(
            entity,
            world_x,
            world_z,
            brush_radius,
            |tile_data, terrain, local_x, local_z| {
                let hit = Vec3::new(local_x, target_height, local_z);
                FlattenTool.apply(&brush, hit, tile_data, terrain, 1.0)
            },
        )
    })
}

/// Add a height delta inside the brush footprint. Positive
/// `delta_height` raises terrain; negative lowers it. Each call is
/// a single stroke step — the C# editor accumulates multiple steps
/// into a logical stroke. Matches the C# signature
/// `AddHeight(Vector2 worldPos, float brushRadius, float
/// deltaHeight, float falloff)`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_editor_add_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    delta_height: f32,
    falloff: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !world_x.is_finite()
            || !world_z.is_finite()
            || !brush_radius.is_finite()
            || brush_radius <= 0.0
            || !delta_height.is_finite()
            || !falloff.is_finite()
            || falloff < 0.0
        {
            set_last_error("non-finite or non-positive editor parameter");
            return StatusCode::InvalidArgument;
        }
        // Compose the per-tick height delta into Raise/Lower's
        // `strength * dt * (max - min)` formula. Use `dt = 1.0` and
        // `strength = |delta_height / (max - min)|` so the resulting
        // peak per-vertex delta at the brush centre matches the C# user
        // input. The sign picks the tool.
        apply_tool_to_overlapping_tiles(
            entity,
            world_x,
            world_z,
            brush_radius,
            |tile_data, terrain, local_x, local_z| {
                let range = acacia_terrain::engine::terrain3d::terrain_data_height_range(terrain);
                let span = (range.1 - range.0).max(f32::EPSILON);
                let strength = (delta_height.abs() / span).clamp(0.0, 1.0);
                let brush = build_brush(brush_radius, falloff, strength);
                let hit = Vec3::new(local_x, 0.0, local_z);
                if delta_height >= 0.0 {
                    RaiseTool.apply(&brush, hit, tile_data, terrain, 1.0)
                } else {
                    LowerTool.apply(&brush, hit, tile_data, terrain, 1.0)
                }
            },
        )
    })
}

/// Smooth terrain heights inside the brush footprint. Pulls each
/// vertex toward the average of its 8 immediate neighbours.
/// `strength` is the per-step blend factor in `[0, 1]`. Matches
/// `Smooth(Vector2 worldPos, float brushRadius, float strength,
/// float falloff)`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_editor_smooth(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    strength: f32,
    falloff: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !world_x.is_finite()
            || !world_z.is_finite()
            || !brush_radius.is_finite()
            || brush_radius <= 0.0
            || !strength.is_finite()
            || !(0.0..=1.0).contains(&strength)
            || !falloff.is_finite()
            || falloff < 0.0
        {
            set_last_error("non-finite or out-of-range editor parameter");
            return StatusCode::InvalidArgument;
        }
        let brush = build_brush(brush_radius, falloff, strength);
        apply_tool_to_overlapping_tiles(
            entity,
            world_x,
            world_z,
            brush_radius,
            |tile_data, terrain, local_x, local_z| {
                let hit = Vec3::new(local_x, 0.0, local_z);
                SmoothTool.apply(&brush, hit, tile_data, terrain, 1.0)
            },
        )
    })
}

/// Flatten terrain to `target_height` inside the brush footprint.
/// `strength` is the per-step blend in `[0, 1]`. Matches
/// `Flatten(Vector2 worldPos, float brushRadius, float targetHeight,
/// float falloff)`. The C# API has no separate strength
/// parameter — `falloff` doubles as the blend curve and the call
/// runs at full strength.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_editor_flatten(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    target_height: f32,
    falloff: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !world_x.is_finite()
            || !world_z.is_finite()
            || !brush_radius.is_finite()
            || brush_radius <= 0.0
            || !target_height.is_finite()
            || !falloff.is_finite()
            || falloff < 0.0
        {
            set_last_error("non-finite or non-positive editor parameter");
            return StatusCode::InvalidArgument;
        }
        let brush = build_brush(brush_radius, falloff, 1.0);
        apply_tool_to_overlapping_tiles(
            entity,
            world_x,
            world_z,
            brush_radius,
            |tile_data, terrain, local_x, local_z| {
                let hit = Vec3::new(local_x, target_height, local_z);
                FlattenTool.apply(&brush, hit, tile_data, terrain, 1.0)
            },
        )
    })
}

/// Paint a single material layer's splatmap weight inside the brush
/// footprint. `layer_index` is the 0-based index into the parent
/// terrain's layer list and must be in `[0, MAX_LAYERS)` — the
/// terrain backing store is 4 splatmap chunks x 4 RGBA channels, so
/// indices `>= 16` can never resolve to a real splat channel.
/// `strength` is the per-step gain in `[0, 1]`. Matches
/// `Paint(Vector2 worldPos, float brushRadius, int layerIndex, float
/// strength, float falloff)`.
///
/// Returns `InvalidArgument` when `layer_index` is negative or
/// `>= MAX_LAYERS`. Previously this path accepted any `u8` value and
/// the underlying tool silently no-op'd when the requested splatmap
/// chunk didn't exist, leaving C# callers unable to distinguish a
/// successful paint from a wasted call against a non-existent layer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_editor_paint(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    layer_index: i32,
    strength: f32,
    falloff: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !world_x.is_finite()
            || !world_z.is_finite()
            || !brush_radius.is_finite()
            || brush_radius <= 0.0
            || !strength.is_finite()
            || !(0.0..=1.0).contains(&strength)
            || !falloff.is_finite()
            || falloff < 0.0
        {
            set_last_error("non-finite or out-of-range editor parameter");
            return StatusCode::InvalidArgument;
        }
        if layer_index < 0 || (layer_index as usize) >= MAX_LAYERS {
            set_last_error(&format!(
                "layer_index out of range [0, {MAX_LAYERS}); got {layer_index}"
            ));
            return StatusCode::InvalidArgument;
        }
        let layer = layer_index as u8;
        let brush = build_brush(brush_radius, falloff, strength);
        apply_tool_to_overlapping_tiles(
            entity,
            world_x,
            world_z,
            brush_radius,
            |tile_data, terrain, local_x, local_z| {
                let hit = Vec3::new(local_x, 0.0, local_z);
                PaintTool::new(layer).apply(&brush, hit, tile_data, terrain, 1.0)
            },
        )
    })
}

/// Toggle the hole bit at every vertex inside the brush footprint.
/// `punch != 0` marks vertices as holes (vertex shader discards,
/// physics returns sentinel); `punch == 0` clears the hole flag.
/// Matches `SetHole(Vector2 worldPos, float brushRadius, bool punch)`
/// through an explicit byte-sized FFI flag. The hole brush always runs
/// at constant falloff because the underlying mask is binary — soft
/// falloff produces noisy rasterised circle edges instead of a clean
/// circular hole.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_editor_set_hole(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    punch: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !world_x.is_finite() || !world_z.is_finite() || !brush_radius.is_finite() || brush_radius <= 0.0 {
            set_last_error("non-finite or non-positive editor parameter");
            return StatusCode::InvalidArgument;
        }
        // Use constant falloff: hole bits are binary, so a falloff
        // curve only changes the rasterised footprint edge stochastically.
        let brush = TerrainBrush {
            radius: brush_radius,
            falloff: BrushFalloff::Constant,
            strength: 1.0,
            shape: BrushShape::Circle,
        };
        apply_tool_to_overlapping_tiles(
            entity,
            world_x,
            world_z,
            brush_radius,
            |tile_data, terrain, local_x, local_z| {
                let hit = Vec3::new(local_x, 0.0, local_z);
                let tool = HoleTool {
                    action: if punch != 0 { HoleAction::Set } else { HoleAction::Clear },
                    threshold: 0.0,
                };
                tool.apply(&brush, hit, tile_data, terrain, 1.0)
            },
        )
    })
}

/// Construct a [`TerrainBrush`] from the C# `(radius, falloff,
/// strength)` triple. `falloff` is a scalar selector: `0` ->
/// constant (sharp), `1` -> linear, anything else -> smooth
/// (smoothstep, the default). Authoring callers that need
/// custom falloff curves can extend this mapping when the C# enum
/// is added — for now the surface mirrors what `TerrainEditor.cs`
/// passes today.
fn build_brush(radius: f32, falloff: f32, strength: f32) -> TerrainBrush {
    let curve = if falloff == 0.0 {
        BrushFalloff::Constant
    } else if (falloff - 1.0).abs() < f32::EPSILON {
        BrushFalloff::Linear
    } else {
        BrushFalloff::Smooth
    };
    TerrainBrush {
        radius,
        falloff: curve,
        strength: strength.clamp(0.0, 1.0),
        shape: BrushShape::Circle,
    }
}

/// Shared dispatch: walk the terrain entity's children, find every
/// tile whose world-space rectangle overlaps the brush footprint,
/// clone the tile asset, run `apply` against the clone, and reload
/// the handle with the mutated copy. Each affected tile also gets
/// its `dirty_region` extended so the upload system picks up the
/// change.
///
/// `apply` returns the modified [`TexelRect`] (passed straight
/// through to `TerrainTile::mark_dirty`) or `None` if the tool
/// no-op'd that tile (e.g. brush radius rounded to zero texels, or
/// the splatmap chunk wasn't allocated). Tiles that no-op are
/// silently skipped — they are not an error.
fn apply_tool_to_overlapping_tiles(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    brush_radius: f32,
    mut apply: impl FnMut(&mut TerrainTileData, &TerrainData, f32, f32) -> Option<TexelRect>,
) -> StatusCode {
    let Some(status) = with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain3D>(e).map(|terrain| terrain.clone()) else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::EntityDead;
        };
        let Some(terrain_data_arc) = terrain.terrain_data().get() else {
            set_last_error("Terrain3D.terrain_data is not loaded");
            return StatusCode::InvalidArgument;
        };
        let terrain_data = (*terrain_data_arc).clone();
        // Translate the cursor into terrain-local space so the
        // tile-overlap math runs against the asset's coordinate
        // frame (matches the read-side FFI's offset handling).
        let local_x = world_x - terrain.world_origin_xz().x;
        let local_z = world_z - terrain.world_origin_xz().y;
        // Collect the candidate tiles up front. We borrow the
        // children list, clone the per-tile (coord, entity, handle)
        // triples, then drop the immutable borrow before we start
        // mutating components / asset handles.
        let mut candidates: Vec<TileEditCandidate> = Vec::new();
        if let Some(children) = world.get_component::<Children>(e) {
            for child in children.0.iter().copied() {
                let Some(tile) = world.get_component::<TerrainTile>(child) else {
                    continue;
                };
                // Active OR Loaded — both have asset bytes in
                // memory. The streaming system promotes Loaded to
                // Active once the GPU upload completes, but the
                // edits should land in the asset either way; the
                // upload system picks the dirty region up on the
                // next tick.
                if !matches!(tile.state, TileState::Active | TileState::Loaded) {
                    continue;
                }
                let Some(handle) = tile.tile_data.clone() else {
                    continue;
                };
                if !tile_overlaps_brush(tile.coord, terrain.tile_world_size(), local_x, local_z, brush_radius) {
                    continue;
                }
                candidates.push(TileEditCandidate {
                    child,
                    coord: tile.coord,
                    handle,
                });
            }
        }
        // Apply the tool to each affected tile. The candidate
        // walked-once iterator decouples the asset mutation from
        // the component mutation; the latter needs a separate
        // `get_component_mut` per child after the asset swap
        // completes.
        for candidate in candidates {
            let Some(current) = candidate.handle.get() else {
                // Race: tile unloaded between collection and apply.
                continue;
            };
            let mut working_copy: acacia_terrain::TerrainTileData = (*current).clone();
            // The tool reads `tile_data.coord`, but the asset's
            // coord field may have been authored at (0, 0) when the
            // tile is loaded from a generic blob. Override with the
            // ECS-side coord so the world-to-texel math lines up.
            acacia_terrain::engine::terrain3d::terrain_tile_data_set_coord(&mut working_copy, candidate.coord);
            // Tools expect positions in the terrain's local frame
            // because tile coords are already local.
            let dirty = apply(&mut working_copy, &terrain_data, local_x, local_z);
            // Swap the modified copy back in. `reload_with` only
            // succeeds when the handle is in the `Loaded` state; if
            // another thread reloaded the asset between our `get`
            // and `reload_with`, our edit is silently dropped — log
            // and continue rather than aborting the stroke.
            if !acacia_loader::engine::handle_reload_with(&candidate.handle, working_copy) {
                tracing::warn!(
                    "terrain editor: tile_data reload_with failed for tile {coord:?}",
                    coord = candidate.coord,
                );
                continue;
            }
            if let Some(rect) = dirty
                && let Some(mut tile_mut) = world.get_component_mut::<TerrainTile>(candidate.child)
            {
                tile_mut.mark_dirty(rect);
            }
        }
        StatusCode::Ok
    }) else {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    };
    status
}

/// Conservative AABB overlap check between a tile's world-space
/// rectangle and a circular brush footprint. Used to skip tiles the
/// brush couldn't possibly touch before we go to the cost of
/// cloning the asset bytes and running the tool. Coordinates are
/// already in the terrain's local frame.
fn tile_overlaps_brush(coord: UVec2, tile_world_size: f32, local_x: f32, local_z: f32, brush_radius: f32) -> bool {
    if tile_world_size <= 0.0 || !tile_world_size.is_finite() {
        return false;
    }
    let x0 = coord.x as f32 * tile_world_size;
    let y0 = coord.y as f32 * tile_world_size;
    let x1 = x0 + tile_world_size;
    let y1 = y0 + tile_world_size;
    // Closest point on the tile rect to the brush centre.
    let cx = local_x.clamp(x0, x1);
    let cz = local_z.clamp(y0, y1);
    let dx = local_x - cx;
    let dz = local_z - cz;
    dx * dx + dz * dz <= brush_radius * brush_radius
}

struct TileEditCandidate {
    child: acacia_core::Entity,
    coord: UVec2,
    handle: acacia_loader::Handle<acacia_terrain::TerrainTileData>,
}
