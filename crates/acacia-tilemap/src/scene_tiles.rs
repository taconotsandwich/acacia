//! Scene tiles: one node instance per cell whose tile names a node asset.
//!
//! [`sync_tilemap_2d_scene_tiles_system`] keeps the instances of every
//! [`Tilemap2D`] in line with its cells. An instance is a child of the
//! tilemap with its root at the cell's centre, turned and mirrored by the
//! cell's flips. It stays while the cell's tile and flips stay, goes when
//! they change, and is not brought back once something else destroyed it.

use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::{AssetId, AssetState, Entity, Vector2};
use acacia_ecs::transform2d::Transform2D;
use acacia_ecs::world::World;
use acacia_ecs::{Component, IncludeInactive, With};
use acacia_loader::AssetServer;
use acacia_node::{NodeAsset, NodeRootPlacement};
use acacia_render2d::{DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit};
use acacia_tilemap_core::engine::{
    GridLayout, SceneTileEdits, SceneTileError, SceneTileKey, report_scene_tile_refusal, spawn_scene_tile,
};
use glam::{IVec2, Vec2};

use crate::tile_data::TileCell2D;
use crate::tilemap::Tilemap2D;
use crate::tileset::Tileset2D;

const FLIP_HORIZONTAL: u64 = 1 << 32;
const FLIP_VERTICAL: u64 = 1 << 33;
const FLIP_DIAGONAL: u64 = 1 << 34;

/// Marks the root of a node instance spawned for a scene tile, and says
/// which cell of which tilemap it stands for. A clone of the tilemap leaves
/// the instance out: the copy spawns its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
#[component(clone = skip_entity)]
pub struct TilemapSceneTileChild2D {
    pub tilemap: Entity,
    pub cell: IVec2,
}

/// What the scene tiles of a tilemap were last synced against. A clone
/// starts without it.
#[derive(Debug, Component)]
#[component(clone = skip)]
pub struct TilemapSceneTileState2D {
    layout: SceneTileLayout,
    /// Tiles whose scene was refused: no cell tries them again.
    refused: HashSet<u32>,
}

/// Everything but the cells that decides which scene a cell spawns and
/// where. A change respawns every instance.
#[derive(Debug, Clone, PartialEq)]
struct SceneTileLayout {
    tileset_id: AssetId,
    tileset: TilesetIdentity,
    grid: GridLayout,
}

/// One loaded tileset value: a reload gives another.
#[derive(Debug, Clone)]
struct TilesetIdentity(Arc<Tileset2D>);

impl PartialEq for TilesetIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// `PreRender` exclusive system that spawns, keeps and removes the node
/// instances of scene tiles for every [`Tilemap2D`], and removes them when
/// the tilemap component goes. A tilemap with no edited cell and no scene
/// still loading costs one check and writes nothing.
pub fn sync_tilemap_2d_scene_tiles_system(world: &mut World) {
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map_or(DEFAULT_PIXELS_PER_UNIT, |ppu| ppu.value());

    let mut candidates = Vec::new();
    world.query_each::<Entity, IncludeInactive, With<Tilemap2D>>(|(_, entity)| {
        candidates.push(entity);
    });
    world.query_each::<Entity, IncludeInactive, With<TilemapSceneTileState2D>>(|(_, entity)| {
        candidates.push(entity);
    });
    candidates.sort_unstable();
    candidates.dedup();

    let mut spawned = false;
    for entity in candidates {
        spawned |= sync_one(world, entity, ppu);
    }
    if spawned {
        world.propagate_active_hierarchy();
    }
}

/// Tell the tilemap that owns it when a scene-tile instance is destroyed,
/// so the cell reads as empty and spawns nothing until its tile changes.
pub(crate) fn register_scene_tile_observer(world: &mut World) {
    world.register_despawn_observer(|world, entity| {
        let Some(child) = world
            .get_component::<TilemapSceneTileChild2D>(entity)
            .map(|child| *child)
        else {
            return;
        };
        let holds_it = world
            .get_component::<Tilemap2D>(child.tilemap)
            .is_some_and(|tilemap| tilemap.instance_at(child.cell.to_script()) == Some(entity));
        if holds_it && let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(child.tilemap) {
            tilemap.scene_tiles_mut().forget(child.cell, entity);
        }
    });
}

/// The record key of `cell`: its tile id and flips, without the tint.
fn tile_key(cell: TileCell2D, tile_id: u32, scene: AssetId) -> SceneTileKey {
    let mut tile = u64::from(tile_id);
    if cell.flip_horizontal() {
        tile |= FLIP_HORIZONTAL;
    }
    if cell.flip_vertical() {
        tile |= FLIP_VERTICAL;
    }
    if cell.flip_diagonal() {
        tile |= FLIP_DIAGONAL;
    }
    SceneTileKey { tile, scene }
}

/// The local transform of an instance at `centre` under the flips of
/// `key`, applied as a tile's shapes take them: diagonal first, then
/// horizontal, then vertical, in a +Y-up cell. A rotation and a mirror of
/// the Y axis give each of the eight results.
fn placement(centre: Vec2, key: SceneTileKey) -> Transform2D {
    let diagonal = key.tile & FLIP_DIAGONAL != 0;
    let sign_x = if key.tile & FLIP_HORIZONTAL != 0 { -1.0 } else { 1.0 };
    let sign_y = if key.tile & FLIP_VERTICAL != 0 { -1.0 } else { 1.0 };
    let (x_axis, y_axis) = if diagonal {
        (Vec2::new(0.0, sign_y), Vec2::new(sign_x, 0.0))
    } else {
        (Vec2::new(sign_x, 0.0), Vec2::new(0.0, sign_y))
    };
    let mirror = x_axis.perp_dot(y_axis);
    Transform2D::identity()
        .with_local_position(centre.to_script())
        .with_local_rotation(x_axis.y.atan2(x_axis.x))
        .with_local_scale(Vector2::new(1.0, mirror))
}

/// The scene tile at `cell`, if its tile names a scene.
fn wanted_at(tilemap: &Tilemap2D, tileset: &Tileset2D, cell: IVec2) -> Option<SceneTileKey> {
    let tile = tilemap.get_tile(cell.to_script());
    let tile_id = tile.tile_id()?;
    let scene = tileset.tile_by_id(tile_id)?.scene?;
    Some(tile_key(tile, tile_id, scene.id()))
}

/// Sync one tilemap and report whether an instance was spawned.
fn sync_one(world: &mut World, entity: Entity, ppu: f32) -> bool {
    let Some(tilemap) = world.get_component::<Tilemap2D>(entity) else {
        remove_all(world, entity);
        return false;
    };
    let Some(tileset) = tilemap.tileset_handle().get().filter(|_| ppu.is_finite() && ppu > 0.0) else {
        return false;
    };
    let layout = SceneTileLayout {
        tileset_id: tilemap.tileset().id(),
        tileset: TilesetIdentity(Arc::clone(&tileset)),
        grid: tilemap.grid(tileset.tile_size, ppu),
    };
    let state = world.get_component::<TilemapSceneTileState2D>(entity);
    let layout_kept = state.as_deref().is_some_and(|state| state.layout == layout);
    if layout_kept && tilemap.scene_tiles().is_settled() {
        return false;
    }
    let mut refused = match state.as_deref() {
        Some(state) if layout_kept => state.refused.clone(),
        _ => HashSet::new(),
    };
    let refused_before = refused.len();
    drop(state);

    let all = !layout_kept || *tilemap.scene_tiles().edits() == SceneTileEdits::All;
    let edited: Vec<(IVec2, Option<SceneTileKey>)> = match tilemap.scene_tiles().edits() {
        SceneTileEdits::Cells(cells) if !all => cells
            .iter()
            .map(|&cell| (cell, wanted_at(&tilemap, &tileset, cell)))
            .collect(),
        _ => tilemap
            .cell_bounds()
            .cells()
            .filter_map(|cell| {
                let cell = cell.to_glam();
                wanted_at(&tilemap, &tileset, cell).map(|key| (cell, Some(key)))
            })
            .collect(),
    };
    let edits_pending = all || !edited.is_empty();
    drop(tilemap);

    let mut retired = Vec::new();
    if edits_pending && let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(entity) {
        let instances = tilemap.scene_tiles_mut();
        if !layout_kept {
            instances.retain(|_| false, &mut retired);
        } else if all {
            let wanted: HashSet<IVec2> = edited.iter().map(|(cell, _)| *cell).collect();
            instances.retain(|cell| wanted.contains(cell), &mut retired);
        }
        for &(cell, wanted) in &edited {
            instances.reconcile(cell, wanted, &mut retired);
        }
        instances.clear_edits();
    }
    for instance in retired {
        if world.is_alive(instance) {
            world.despawn_recursive(instance);
        }
    }

    let waiting = world
        .get_component::<Tilemap2D>(entity)
        .map(|tilemap| tilemap.scene_tiles().waiting())
        .unwrap_or_default();
    let mut settled = Vec::new();
    for (cell, key) in waiting {
        let tile_id = key.tile as u32;
        if refused.contains(&tile_id) {
            settled.push((cell, key, None));
            continue;
        }
        let Some(scene) = loaded_scene(world, key.scene) else {
            continue;
        };
        let instance = match scene {
            Ok(scene) => spawn_scene_tile(
                world,
                entity,
                key.scene,
                acacia_node::engine::node_asset_file(&scene),
                Some(NodeRootPlacement::D2(placement(layout.grid.center(cell), key))),
            ),
            Err(error) => Err(error),
        };
        match instance {
            Ok(root) => {
                world.add_component(root, TilemapSceneTileChild2D { tilemap: entity, cell });
                settled.push((cell, key, Some(root)));
            }
            Err(error) => {
                report_scene_tile_refusal(world, key.scene, tile_id, &error);
                refused.insert(tile_id);
                settled.push((cell, key, None));
            }
        }
    }

    let spawned = settled.iter().any(|(_, _, instance)| instance.is_some());
    if !settled.is_empty()
        && let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(entity)
    {
        for (cell, key, instance) in settled {
            tilemap.scene_tiles_mut().settle(cell, key, instance);
        }
    }
    if !layout_kept || refused.len() != refused_before {
        world.add_component(entity, TilemapSceneTileState2D { layout, refused });
    }
    spawned
}

/// The loaded node asset `scene`: `None` while it loads, and the refusal
/// when it cannot load.
fn loaded_scene(world: &World, scene: AssetId) -> Option<Result<Arc<NodeAsset>, SceneTileError>> {
    let server = world.get_resource::<AssetServer>()?;
    let handle = server
        .get_handle::<NodeAsset>(scene)
        .unwrap_or_else(|| server.load::<NodeAsset>(scene));
    match handle.state() {
        AssetState::Loaded => handle.get().map(Ok),
        AssetState::NotLoaded | AssetState::Loading => None,
        AssetState::Failed | AssetState::Missing => Some(Err(SceneTileError::Unavailable)),
    }
}

/// Remove the instances and the state of an entity whose tilemap is gone.
fn remove_all(world: &mut World, entity: Entity) {
    let instances: Vec<Entity> = world
        .collect_descendants(entity)
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapSceneTileChild2D>(*child)
                .is_some_and(|marker| marker.tilemap == entity)
        })
        .collect();
    for instance in instances {
        if world.is_alive(instance) {
            world.despawn_recursive(instance);
        }
    }
    world.remove_component::<TilemapSceneTileState2D>(entity);
}

#[cfg(test)]
#[path = "tests/scene_tiles/mod.rs"]
mod tests;
