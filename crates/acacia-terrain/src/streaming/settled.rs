//! Leaving a terrain alone while nothing its streaming reads has changed.

use std::sync::Weak;

use acacia_core::ComponentTypeId;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::{ChangeCursor, ChangeReader};

use super::*;

/// The inputs of the last streaming pass over each terrain.
#[derive(Default)]
pub(super) struct StreamedTerrains(HashMap<Entity, StreamedTerrain>);

impl Resource for StreamedTerrains {}

#[cfg(test)]
impl StreamedTerrains {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Everything a streaming pass over one terrain reads, taken before the pass
/// runs. A pass is a function of these inputs, and its own writes to the
/// terrain and its tiles count as changes, so while they all stand another
/// pass would change nothing.
struct StreamedTerrain {
    /// The change clock: any later write to the terrain, its list of children
    /// or one of its tiles is stamped past it.
    at: ChangeCursor,
    sources: Vec<Vec3>,
    server_present: bool,
    terrain_data: Option<Weak<TerrainData>>,
    /// Tiles of the whole world, which a tile component taken off its entity
    /// changes without a stamp.
    tile_count: usize,
    /// The tiles that hold an asset, which loads and reloads outside the ECS.
    resident: Vec<(Entity, TileAsset)>,
}

/// What a pass reads of a tile's asset. The weak reference keeps the address
/// from being given to a reloaded payload.
struct TileAsset {
    state: AssetState,
    payload: Option<Weak<TerrainTileData>>,
}

impl TileAsset {
    fn read(handle: &Handle<TerrainTileData>) -> Self {
        // A load publishes its payload before its state, so a load that ends
        // between the two reads leaves a state the next comparison differs on.
        let state = handle.state();
        Self {
            state,
            payload: handle.get().as_ref().map(Arc::downgrade),
        }
    }

    fn stands(&self, handle: &Handle<TerrainTileData>) -> bool {
        self.state == handle.state() && is_same(self.payload.as_ref(), handle.get().as_ref())
    }
}

fn is_same<T>(before: Option<&Weak<T>>, now: Option<&Arc<T>>) -> bool {
    match (before, now) {
        (None, None) => true,
        (Some(before), Some(now)) => std::ptr::eq(before.as_ptr(), Arc::as_ptr(now)),
        _ => false,
    }
}

impl StreamedTerrain {
    fn read(world: &World, terrain_entity: Entity, sources: &[Vec3]) -> Option<Self> {
        let terrain = world.get_component::<Terrain3D>(terrain_entity)?;
        let children = world.get_component::<Children>(terrain_entity);
        let children = children.iter().flat_map(|children| children.0.iter());
        let resident = children.filter_map(|&child| {
            let tile = world.get_component::<TerrainTile>(child)?;
            Some((child, TileAsset::read(tile.tile_data.as_ref()?)))
        });
        Some(Self {
            at: world.change_cursor(),
            sources: sources.to_vec(),
            server_present: world.get_resource::<AssetServer>().is_some(),
            terrain_data: terrain.terrain_data.get().as_ref().map(Arc::downgrade),
            tile_count: tile_count(world),
            resident: resident.collect(),
        })
    }

    fn stands(&self, world: &World, terrain_entity: Entity, sources: &[Vec3]) -> bool {
        self.sources == sources
            && self.server_present == world.get_resource::<AssetServer>().is_some()
            && self.tile_count == tile_count(world)
            && !self.was_written(world, terrain_entity)
            && world
                .get_component::<Terrain3D>(terrain_entity)
                .is_some_and(|terrain| is_same(self.terrain_data.as_ref(), terrain.terrain_data.get().as_ref()))
            && self.resident.iter().all(|(entity, asset)| {
                let tile = world.get_component::<TerrainTile>(*entity);
                tile.is_some_and(|tile| tile.tile_data.as_ref().is_some_and(|handle| asset.stands(handle)))
            })
    }

    /// Whether the terrain, its list of children or one of its tiles was
    /// added or written since.
    fn was_written(&self, world: &World, terrain_entity: Entity) -> bool {
        let read = world.change_read(&ChangeReader::from_cursor(self.at));
        let written = |type_id| {
            world
                .component_change_by_id(terrain_entity, type_id, read)
                .is_none_or(|change| change.added || change.changed)
        };
        written(ComponentTypeId::of::<Terrain3D>())
            || written(ComponentTypeId::of::<Children>())
            || world
                .iter_component_changes_by_id(ComponentTypeId::of::<TerrainTile>(), read)
                .any(|tile| {
                    let parent = world.get_component::<Parent>(tile.entity);
                    parent.is_some_and(|parent| parent.0 == terrain_entity)
                })
    }
}

fn tile_count(world: &World) -> usize {
    let tables = world.archetypes().tables();
    tables
        .filter(|table| table.has_component(ComponentTypeId::of::<TerrainTile>()))
        .map(|table| table.len())
        .sum()
}

/// Whether nothing that a pass over `terrain_entity` around `sources` reads
/// has changed since the last one.
pub(super) fn is_settled(world: &World, terrain_entity: Entity, sources: &[Vec3]) -> bool {
    world.get_resource::<StreamedTerrains>().is_some_and(|streamed| {
        let last = streamed.0.get(&terrain_entity);
        last.is_some_and(|last| last.stands(world, terrain_entity, sources))
    })
}

/// Remember what the pass about to run over `terrain_entity` reads.
pub(super) fn remember_inputs(world: &mut World, terrain_entity: Entity, sources: &[Vec3]) {
    if let Some(inputs) = StreamedTerrain::read(world, terrain_entity, sources) {
        if world.get_resource::<StreamedTerrains>().is_none() {
            world.insert_resource(StreamedTerrains::default());
        }
        world
            .resource_mut::<StreamedTerrains>()
            .0
            .insert(terrain_entity, inputs);
    }
}

/// Forget the terrains that are gone.
pub(super) fn forget_dead_terrains(world: &mut World) {
    let any_dead = world
        .get_resource::<StreamedTerrains>()
        .is_some_and(|streamed| streamed.0.keys().any(|terrain| !world.is_alive(*terrain)));
    if !any_dead {
        return;
    }
    let mut streamed = std::mem::take(&mut *world.resource_mut::<StreamedTerrains>());
    streamed.0.retain(|terrain, _| world.is_alive(*terrain));
    *world.resource_mut::<StreamedTerrains>() = streamed;
}
