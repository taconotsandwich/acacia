//! Scene tiles: the per-cell record of the node instances a tilemap spawns
//! for tiles that name a node asset, and the spawn both dimensions share.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use acacia_core::{AssetId, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::world::World;
use acacia_loader::AssetServer;
use acacia_loader::error::AssetError;
use acacia_node::{
    NodeComponentRegistry, NodeError, NodeFile, NodeInstanceSource, NodeInstantiationOptions, NodeRootPlacement,
};

/// Edited cells a tilemap lists one by one before it asks for a pass over
/// every cell instead.
const MAX_TOUCHED_CELLS: usize = 1024;

/// What a cell's instance was spawned for. A cell whose tile still gives
/// the same key keeps its instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneTileKey {
    /// The tile id with the cell's flips or orientation, as the tilemap
    /// packs them.
    pub tile: u64,
    /// The node asset the tile names.
    pub scene: AssetId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// The scene has not been spawned yet: it may still be loading.
    Waiting,
    Live(Entity),
    /// The scene was refused, or its instance was destroyed. Nothing spawns
    /// until the cell's key changes.
    Gone,
}

#[derive(Debug, Clone, Copy)]
struct Record {
    key: SceneTileKey,
    slot: Slot,
}

/// The cells a tilemap edited since its scene tiles were last synced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SceneTileEdits<K> {
    /// Any cell may have changed.
    All,
    Cells(Vec<K>),
}

/// The scene-tile instances of one tilemap by cell, with the edits its sync
/// has yet to see.
///
/// A clone holds no instance and asks for a pass over every cell: the
/// instances belong to the tilemap they were spawned under, and the copy
/// spawns its own.
#[derive(Debug)]
pub struct SceneTileInstances<K> {
    cells: HashMap<K, Record>,
    waiting: HashSet<K>,
    edits: SceneTileEdits<K>,
}

impl<K> Default for SceneTileInstances<K> {
    fn default() -> Self {
        Self {
            cells: HashMap::new(),
            waiting: HashSet::new(),
            edits: SceneTileEdits::All,
        }
    }
}

impl<K> Clone for SceneTileInstances<K> {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl<K: Copy + Eq + Hash> SceneTileInstances<K> {
    /// The instance spawned for `cell`, or `None` when the cell has no
    /// scene tile, its scene has not spawned, or its instance was destroyed.
    pub fn instance_at(&self, cell: K) -> Option<Entity> {
        match self.cells.get(&cell)?.slot {
            Slot::Live(entity) => Some(entity),
            Slot::Waiting | Slot::Gone => None,
        }
    }

    /// Note that the tile at `cell` changed.
    pub fn touch(&mut self, cell: K) {
        if let SceneTileEdits::Cells(cells) = &mut self.edits {
            if cells.len() < MAX_TOUCHED_CELLS {
                cells.push(cell);
            } else {
                self.edits = SceneTileEdits::All;
            }
        }
    }

    /// Note that any cell may have changed.
    pub fn touch_all(&mut self) {
        self.edits = SceneTileEdits::All;
    }

    /// The edits the next sync has to look at.
    pub fn edits(&self) -> &SceneTileEdits<K> {
        &self.edits
    }

    /// Whether a sync has nothing to do: no cell was edited and no scene is
    /// waiting to spawn.
    pub fn is_settled(&self) -> bool {
        self.waiting.is_empty() && self.edits == SceneTileEdits::Cells(Vec::new())
    }

    /// Forget the edits: the sync has looked at them.
    pub fn clear_edits(&mut self) {
        self.edits = SceneTileEdits::Cells(Vec::new());
    }

    /// Bring `cell` in line with `wanted`, the key of its scene tile or
    /// `None` when it has none. A cell that already answers to `wanted`
    /// keeps its record; any other record is dropped and its instance, if
    /// alive, pushed to `retired` for the caller to despawn, and a wanted
    /// scene starts waiting to spawn.
    pub fn reconcile(&mut self, cell: K, wanted: Option<SceneTileKey>, retired: &mut Vec<Entity>) {
        if self.cells.get(&cell).map(|record| record.key) == wanted {
            return;
        }
        if let Some(Record {
            slot: Slot::Live(entity),
            ..
        }) = self.cells.remove(&cell)
        {
            retired.push(entity);
        }
        match wanted {
            Some(key) => {
                self.cells.insert(
                    cell,
                    Record {
                        key,
                        slot: Slot::Waiting,
                    },
                );
                self.waiting.insert(cell);
            }
            None => {
                self.waiting.remove(&cell);
            }
        }
    }

    /// Drop the record of every cell `keep` turns down, pushing its live
    /// instance to `retired`.
    pub fn retain(&mut self, keep: impl Fn(&K) -> bool, retired: &mut Vec<Entity>) {
        self.cells.retain(|cell, record| {
            if keep(cell) {
                return true;
            }
            if let Slot::Live(entity) = record.slot {
                retired.push(entity);
            }
            false
        });
        self.waiting.retain(|cell| self.cells.contains_key(cell));
    }

    /// The cells whose scene has yet to spawn, with their keys.
    pub fn waiting(&self) -> Vec<(K, SceneTileKey)> {
        self.waiting
            .iter()
            .filter_map(|cell| self.cells.get(cell).map(|record| (*cell, record.key)))
            .collect()
    }

    /// Whether a scene is waiting to spawn.
    pub fn has_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// End the wait of `cell` for the scene of `key` with its spawned
    /// `instance`, or with `None` when the scene was refused. A cell that
    /// has since moved to another key is left alone and `false` returned,
    /// so the caller despawns the instance.
    pub fn settle(&mut self, cell: K, key: SceneTileKey, instance: Option<Entity>) -> bool {
        match self.cells.get_mut(&cell) {
            Some(record) if record.key == key && record.slot == Slot::Waiting => {
                record.slot = instance.map_or(Slot::Gone, Slot::Live);
                self.waiting.remove(&cell);
                true
            }
            _ => false,
        }
    }

    /// Note that `instance`, spawned for `cell`, was destroyed. The cell
    /// spawns nothing until its tile changes. Returns whether the cell held
    /// that instance.
    pub fn forget(&mut self, cell: K, instance: Entity) -> bool {
        match self.cells.get_mut(&cell) {
            Some(record) if record.slot == Slot::Live(instance) => {
                record.slot = Slot::Gone;
                true
            }
            _ => false,
        }
    }

    /// Every live instance.
    pub fn instances(&self) -> Vec<Entity> {
        self.cells
            .values()
            .filter_map(|record| match record.slot {
                Slot::Live(entity) => Some(entity),
                Slot::Waiting | Slot::Gone => None,
            })
            .collect()
    }
}

/// Why a scene tile's node asset was not spawned.
#[derive(Debug, thiserror::Error)]
pub enum SceneTileError {
    /// The scene holds the tilemap that would spawn it, in itself or in a
    /// scene tile of its own.
    #[error("the scene contains the tilemap that spawns it")]
    Recursive,
    /// The node asset failed to load or does not exist.
    #[error("the scene asset is not available")]
    Unavailable,
    /// The world has no [`NodeComponentRegistry`].
    #[error("the world has no node component registry")]
    MissingRegistry,
    /// The node file cannot be spawned as one instance: it needs exactly
    /// one root.
    #[error(transparent)]
    Node(#[from] NodeError),
}

/// Spawn `file`, the node asset `scene`, as a child of `tilemap` and return
/// the root, which sits at `placement` or, without one, where the asset
/// puts it. The asset must have exactly
/// one root, and `tilemap` must not itself be part of an instance of
/// `scene`: a scene that holds its own tilemap would spawn without end.
pub fn spawn_scene_tile(
    world: &mut World,
    tilemap: Entity,
    scene: AssetId,
    file: &NodeFile,
    placement: Option<NodeRootPlacement>,
) -> Result<Entity, SceneTileError> {
    if is_inside_instance_of(world, tilemap, scene) {
        return Err(SceneTileError::Recursive);
    }
    let registry = world
        .remove_resource::<NodeComponentRegistry>()
        .ok_or(SceneTileError::MissingRegistry)?;
    let result = acacia_node::instantiate_node_file_with_sources(
        world,
        &registry,
        file,
        NodeInstantiationOptions {
            asset_id: Some(scene),
            root_placement: placement,
            ..Default::default()
        },
    );
    world.insert_resource(registry);
    let instance = result?;
    let root = instance.load.root_entities[0];
    world.set_parent(root, tilemap);
    acacia_node::mark_node_entities(world, &instance.load.all_entities);
    Ok(root)
}

/// Whether `entity` or one of its ancestors was spawned from `scene`.
fn is_inside_instance_of(world: &World, entity: Entity, scene: AssetId) -> bool {
    let mut current = Some(entity);
    while let Some(entity) = current {
        if world
            .get_component::<NodeInstanceSource>(entity)
            .is_some_and(|source| source.asset_id == Some(scene))
        {
            return true;
        }
        current = world.get_component::<Parent>(entity).map(|parent| parent.0);
    }
    false
}

/// Report through the asset server's diagnostics, once per asset, that
/// tile `tile_id` could not spawn `scene`.
pub fn report_scene_tile_refusal(world: &World, scene: AssetId, tile_id: u32, error: &SceneTileError) {
    if let Some(server) = world.get_resource::<AssetServer>() {
        server.report_failure_once(
            scene,
            Some(&AssetError::Provider(format!(
                "tile {tile_id} cannot spawn it as a scene tile: {error}"
            ))),
        );
    }
}

#[cfg(test)]
#[path = "tests/scene_tiles.rs"]
mod tests;
