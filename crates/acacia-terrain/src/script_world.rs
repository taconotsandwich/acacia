//! The Rust script twins of the C# `Terrain3D` and `TerrainStreamingSource`
//! calls that reach past one component: the node lookups, the queries over a
//! terrain's `TerrainTile` children, and the tile writes.
//!
//! Each call reaches the world only through the `ScriptCtx` by-name API, never
//! through a type id of the calling image, so it holds in a script plugin as
//! in the host. The queries sample through [`TerrainSurface`] and the writes run
//! the `engine::terrain3d` tile functions, the code the C ABI runs.

use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Borrow, Entity};
use acacia_script_host::ctx::ScriptCtx;
use glam::UVec2;

use crate::engine::terrain3d::{
    CheckedTileContent, check_tile_cell_unlisted, check_tile_content, check_tile_coord, fill_script_tile,
    release_script_tile, replace_tile_content,
};
use crate::{
    Terrain3D, TerrainGpuReleaseQueue, TerrainStreamingSource, TerrainSurface, TerrainTile, TerrainTileContent,
    TerrainTileError,
};

/// Where a [`Terrain3D::raycast`] met the terrain.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TerrainHit {
    /// The point of the surface the ray met, in world space.
    pub point: Vector3,
    /// The surface normal there.
    pub normal: Vector3,
    /// How far along the ray the point lies, in world units.
    pub distance: f32,
}

impl Terrain3D {
    /// The `Terrain3D` of `terrain`, or `None` when the node carries none.
    pub fn of<'c>(ctx: &'c ScriptCtx<'_>, terrain: Entity) -> Option<Borrow<'c, Terrain3D>> {
        ctx.get_on::<Terrain3D>(terrain)
    }

    /// The `Terrain3D` of `terrain` to change, or `None` when the node
    /// carries none.
    pub fn of_mut<'c>(ctx: &'c mut ScriptCtx<'_>, terrain: Entity) -> Option<&'c mut Terrain3D> {
        ctx.get_on_mut::<Terrain3D>(terrain)
    }

    /// The bilinear terrain height at `position`'s XZ (Y is ignored), or
    /// `None` off the terrain, on a hole, or over a tile not streamed in yet.
    pub fn sample_height(ctx: &ScriptCtx<'_>, terrain: Entity, position: Vector3) -> Option<f32> {
        surface(ctx, terrain)?.height(position.to_glam())
    }

    /// The surface normal at `position`'s XZ, or `None` where
    /// [`sample_height`](Self::sample_height) has no height.
    pub fn sample_normal(ctx: &ScriptCtx<'_>, terrain: Entity, position: Vector3) -> Option<Vector3> {
        surface(ctx, terrain)?.normal(position.to_glam()).to_script()
    }

    /// The splatmap weights at `position`'s XZ, one in `[0, 1]` per terrain
    /// layer, or `None` where [`sample_height`](Self::sample_height) has no
    /// height.
    pub fn sample_splat(ctx: &ScriptCtx<'_>, terrain: Entity, position: Vector3) -> Option<Vec<f32>> {
        surface(ctx, terrain)?.splat(position.to_glam())
    }

    /// Whether `position`'s XZ falls on a terrain hole, or `None` off the
    /// terrain or over a tile not streamed in yet.
    pub fn is_hole(ctx: &ScriptCtx<'_>, terrain: Entity, position: Vector3) -> Option<bool> {
        surface(ctx, terrain)?.is_hole(position.to_glam())
    }

    /// Cast a ray against the terrain heightmap, on the CPU and apart from
    /// physics, stepping one heightmap vertex at a time. `direction` needs no
    /// unit length. Returns the first hit within `max_distance`, or `None` on a
    /// miss.
    pub fn raycast(
        ctx: &ScriptCtx<'_>,
        terrain: Entity,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
    ) -> Option<TerrainHit> {
        let surface = surface(ctx, terrain)?;
        let hit = surface.raycast(
            origin.to_glam(),
            direction.to_glam(),
            max_distance,
            surface.vertex_spacing()?,
        )?;
        Some(TerrainHit {
            point: hit.position.to_script(),
            normal: hit.normal.to_script(),
            distance: hit.distance,
        })
    }

    /// Create a script-owned tile at the empty, unlisted cell `(x, y)` from
    /// `content`.
    ///
    /// Fails with [`TerrainTileError::Occupied`] when the cell already holds a
    /// tile or when the loaded [`TerrainData`](crate::TerrainData) asset lists
    /// an authored tile at `(x, y)` (even if that tile has not streamed in yet).
    ///
    /// The tile is resident at once, whatever the distance to a streaming
    /// source. Streaming never evicts script-created tiles, and reimporting or
    /// reloading `TerrainData` never removes them: only
    /// [`release_tile`](Self::release_tile) does. If a reloaded `TerrainData`
    /// later lists an authored tile at a cell a script already filled, the
    /// script's tile stays until released and logs one warning.
    pub fn create_tile(
        ctx: &mut ScriptCtx<'_>,
        terrain: Entity,
        x: u32,
        y: u32,
        content: TerrainTileContent<'_>,
    ) -> Result<(), TerrainTileError> {
        let coord = UVec2::new(x, y);
        let content = {
            let component = ctx.get_on::<Terrain3D>(terrain).ok_or(TerrainTileError::NotTerrain)?;
            let checked = check_tile_content(&component, coord, &content)?;
            check_tile_cell_unlisted(&component, coord)?;
            checked
        };
        let tile = tile_mut(ctx, terrain, coord).ok_or(TerrainTileError::NotSpawned)?;
        fill_script_tile(tile, content)
    }

    /// Replace the whole content of the resident (`Loaded` or `Active`) tile
    /// at `(x, y)` with `content`.
    ///
    /// On a cell listed by [`TerrainData`](crate::TerrainData), this changes
    /// the running copy on this terrain node only; the tile asset on disk and
    /// any shared asset cache entry are untouched, and streaming still owns
    /// the tile's residency.
    pub fn update_tile(
        ctx: &mut ScriptCtx<'_>,
        terrain: Entity,
        x: u32,
        y: u32,
        content: TerrainTileContent<'_>,
    ) -> Result<(), TerrainTileError> {
        let coord = UVec2::new(x, y);
        let content = checked_content(ctx, terrain, coord, content)?;
        let tile = tile_mut(ctx, terrain, coord).ok_or(TerrainTileError::NotResident)?;
        replace_tile_content(tile, content)
    }

    /// Release the script-created tile at `(x, y)`: its data is dropped and
    /// its GPU slot freed, and the cell is empty again.
    pub fn release_tile(ctx: &mut ScriptCtx<'_>, terrain: Entity, x: u32, y: u32) -> Result<(), TerrainTileError> {
        let coord = UVec2::new(x, y);
        let component = ctx.get_on::<Terrain3D>(terrain).ok_or(TerrainTileError::NotTerrain)?;
        check_tile_coord(&component, coord)?;
        drop(component);
        let tile = tile_mut(ctx, terrain, coord).ok_or(TerrainTileError::NoTile)?;
        release_script_tile(tile)?;
        if let Some(mut queue) = ctx.resource_mut::<TerrainGpuReleaseQueue>() {
            queue.enqueue(terrain, coord);
        }
        Ok(())
    }
}

impl TerrainStreamingSource {
    /// The `TerrainStreamingSource` of `node`, or `None` when the node
    /// carries none.
    pub fn of<'c>(ctx: &'c ScriptCtx<'_>, node: Entity) -> Option<Borrow<'c, TerrainStreamingSource>> {
        ctx.get_on::<TerrainStreamingSource>(node)
    }
}

/// The surface of `terrain` over its tile children, or `None` when the node
/// carries no `Terrain3D` or its data has not loaded.
fn surface(ctx: &ScriptCtx<'_>, terrain: Entity) -> Option<TerrainSurface> {
    let component = ctx.get_on::<Terrain3D>(terrain)?;
    let tiles = ctx
        .children(terrain)
        .into_iter()
        .filter_map(|child| ctx.get_on::<TerrainTile>(child));
    TerrainSurface::new(&component, tiles)
}

fn checked_content(
    ctx: &ScriptCtx<'_>,
    terrain: Entity,
    coord: UVec2,
    content: TerrainTileContent<'_>,
) -> Result<CheckedTileContent, TerrainTileError> {
    let component = ctx.get_on::<Terrain3D>(terrain).ok_or(TerrainTileError::NotTerrain)?;
    check_tile_content(&component, coord, &content)
}

/// The tile child of `terrain` at `coord`, to change.
fn tile_mut<'c>(ctx: &'c mut ScriptCtx<'_>, terrain: Entity, coord: UVec2) -> Option<&'c mut TerrainTile> {
    let child = ctx.children(terrain).into_iter().find(|child| {
        ctx.get_on::<TerrainTile>(*child)
            .is_some_and(|tile| tile.coord == coord)
    })?;
    ctx.get_on_mut::<TerrainTile>(child)
}

#[cfg(test)]
#[path = "tests/script_world/mod.rs"]
mod tests;
