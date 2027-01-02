//! Scene tiles: one node instance per cell whose tile names a node asset.
//!
//! [`sync_tilemap_3d_scene_tiles_system`] keeps the instances of every
//! [`Tilemap3D`] in line with its cells. An instance is a child of the
//! tilemap with its root placed as the tile's parts are: at the cell's
//! anchor point, turned by the cell's orientation. It stays while the
//! cell's tile and orientation stay, goes when they change, and is not
//! brought back once something else destroyed it.

use crate::engine::Tilemap3DHandles;
use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::{AssetId, AssetState, Entity};
use acacia_ecs::transform3d::Transform3D;
use acacia_ecs::world::World;
use acacia_ecs::{Component, IncludeInactive, With};
use acacia_loader::AssetServer;
use acacia_node::{NodeAsset, NodeRootPlacement};
use acacia_tilemap_core::engine::{
    SceneTileEdits, SceneTileError, SceneTileKey, report_scene_tile_refusal, spawn_scene_tile,
};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use glam::{IVec3, Quat, Vec3};

use super::cells::TileCell3D;
use super::tilemap::{Tilemap3D, TilemapCellLayout};
use super::tileset::Tileset3D;

const ORIENTATION_SHIFT: u32 = 32;

/// Marks the root of a node instance spawned for a scene tile, and says
/// which cell of which tilemap it stands for. A clone of the tilemap leaves
/// the instance out: the copy spawns its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
#[component(clone = skip_entity)]
pub struct TilemapSceneTileChild3D {
    pub tilemap: Entity,
    pub cell: IVec3,
}

/// What the scene tiles of a tilemap were last synced against. A clone
/// starts without it.
#[derive(Debug, Component)]
#[component(clone = skip)]
pub struct TilemapSceneTileState3D {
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
    cell_size: Vec3,
    tile_anchor: Vec3,
    cell_layout: TilemapCellLayout,
    stagger_axis: TilemapStaggerAxis,
    stagger_index: TilemapStaggerIndex,
    hex_side_length: f32,
}

/// One loaded tileset value: a reload gives another.
#[derive(Debug, Clone)]
struct TilesetIdentity(Arc<Tileset3D>);

impl PartialEq for TilesetIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// `PreRender` exclusive system that spawns, keeps and removes the node
/// instances of scene tiles for every [`Tilemap3D`], and removes them when
/// the tilemap component goes. A tilemap with no edited cell and no scene
/// still loading costs one check and writes nothing.
pub fn sync_tilemap_3d_scene_tiles_system(world: &mut World) {
    let mut candidates = Vec::new();
    world.query_each::<Entity, IncludeInactive, With<Tilemap3D>>(|(_, entity)| {
        candidates.push(entity);
    });
    world.query_each::<Entity, IncludeInactive, With<TilemapSceneTileState3D>>(|(_, entity)| {
        candidates.push(entity);
    });
    candidates.sort_unstable();
    candidates.dedup();

    let mut spawned = false;
    for entity in candidates {
        spawned |= sync_one(world, entity);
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
            .get_component::<TilemapSceneTileChild3D>(entity)
            .map(|child| *child)
        else {
            return;
        };
        let holds_it = world
            .get_component::<Tilemap3D>(child.tilemap)
            .is_some_and(|tilemap| tilemap.instance_at(child.cell.to_script()) == Some(entity));
        if holds_it && let Some(mut tilemap) = world.get_component_mut::<Tilemap3D>(child.tilemap) {
            tilemap.scene_tiles_mut().forget(child.cell, entity);
        }
    });
}

/// The record key of `cell`: its tile id and orientation.
fn tile_key(cell: TileCell3D, tile_id: u32, scene: AssetId) -> SceneTileKey {
    SceneTileKey {
        tile: u64::from(tile_id) | (u64::from(cell.orientation().index()) << ORIENTATION_SHIFT),
        scene,
    }
}

/// The local transform of the instance of `key` at `cell`: where the
/// tile's parts go, see [`Tilemap3D::tile_placement`].
fn placement(tilemap: &Tilemap3D, cell: IVec3, cell_tile: TileCell3D) -> Transform3D {
    let placed = tilemap.tile_affine(cell, cell_tile.orientation());
    Transform3D::identity()
        .with_local_position(Vec3::from(placed.translation).to_script())
        .with_local_rotation(Quat::from_mat3a(&placed.matrix3).to_script())
}

/// The scene tile at `cell`, if its tile names a scene.
fn wanted_at(tilemap: &Tilemap3D, tileset: &Tileset3D, cell: IVec3) -> Option<SceneTileKey> {
    let tile = tilemap.get_tile(cell.to_script());
    let tile_id = tile.tile_id()?;
    let scene = tileset.tile_by_id(tile_id)?.scene?;
    Some(tile_key(tile, tile_id, scene.id()))
}

/// Sync one tilemap and report whether an instance was spawned.
fn sync_one(world: &mut World, entity: Entity) -> bool {
    let Some(tilemap) = world.get_component::<Tilemap3D>(entity) else {
        remove_all(world, entity);
        return false;
    };
    let Some(tileset) = tilemap.tileset_handle().get() else {
        return false;
    };
    let layout = SceneTileLayout {
        tileset_id: tilemap.tileset().id(),
        tileset: TilesetIdentity(Arc::clone(&tileset)),
        cell_size: tilemap.cell_size().to_glam(),
        tile_anchor: tilemap.tile_anchor().to_glam(),
        cell_layout: tilemap.cell_layout(),
        stagger_axis: tilemap.stagger_axis(),
        stagger_index: tilemap.stagger_index(),
        hex_side_length: tilemap.hex_side_length(),
    };
    let state = world.get_component::<TilemapSceneTileState3D>(entity);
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
    let edited: Vec<(IVec3, Option<SceneTileKey>)> = match tilemap.scene_tiles().edits() {
        SceneTileEdits::Cells(cells) if !all => cells
            .iter()
            .map(|&cell| (cell, wanted_at(&tilemap, &tileset, cell)))
            .collect(),
        _ => tilemap
            .get_used_cells()
            .filter_map(|(cell, _)| {
                let cell = cell.to_glam();
                wanted_at(&tilemap, &tileset, cell).map(|key| (cell, Some(key)))
            })
            .collect(),
    };
    let edits_pending = all || !edited.is_empty();
    drop(tilemap);

    let mut retired = Vec::new();
    if edits_pending && let Some(mut tilemap) = world.get_component_mut::<Tilemap3D>(entity) {
        let instances = tilemap.scene_tiles_mut();
        if !layout_kept {
            instances.retain(|_| false, &mut retired);
        } else if all {
            let wanted: HashSet<IVec3> = edited.iter().map(|(cell, _)| *cell).collect();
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
        .get_component::<Tilemap3D>(entity)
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
        let placed = world
            .get_component::<Tilemap3D>(entity)
            .map(|tilemap| placement(&tilemap, cell, tilemap.get_tile(cell.to_script())));
        let instance = match (scene, placed) {
            (Ok(scene), Some(placed)) => spawn_scene_tile(
                world,
                entity,
                key.scene,
                acacia_node::engine::node_asset_file(&scene),
                Some(NodeRootPlacement::D3(placed)),
            ),
            (Err(error), _) => Err(error),
            (Ok(_), None) => continue,
        };
        match instance {
            Ok(root) => {
                world.add_component(root, TilemapSceneTileChild3D { tilemap: entity, cell });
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
        && let Some(mut tilemap) = world.get_component_mut::<Tilemap3D>(entity)
    {
        for (cell, key, instance) in settled {
            tilemap.scene_tiles_mut().settle(cell, key, instance);
        }
    }
    if !layout_kept || refused.len() != refused_before {
        world.add_component(entity, TilemapSceneTileState3D { layout, refused });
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
                .get_component::<TilemapSceneTileChild3D>(*child)
                .is_some_and(|marker| marker.tilemap == entity)
        })
        .collect();
    for instance in instances {
        if world.is_alive(instance) {
            world.despawn_recursive(instance);
        }
    }
    world.remove_component::<TilemapSceneTileState3D>(entity);
}
