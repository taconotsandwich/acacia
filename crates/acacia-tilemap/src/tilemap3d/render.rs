//! Draw each `Tilemap3D` chunk as static instance batches.
//!
//! Every allocated chunk owns one [`StaticInstanceOwner`] `(tilemap, key)`.
//! Its instances are one per occupied cell and tile part, grouped by (tile,
//! part) into one [`StaticInstanceBatch`] each, so a floor of one tile draws
//! in one call per chunk. A chunk rebuilds when its revision changes; a new
//! tileset, transform, cell size, tile anchor or shadow setting rebuilds
//! them all. A chunk whose tileset or meshes are still loading keeps what it
//! drew and retries next frame.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::transform3d::GlobalTransform3D;
use acacia_ecs::world::World;
use acacia_ecs::{Active, Resource, With};
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_mesh::{BoundingBox, Mesh};
use acacia_render3d::{
    InstanceData, InstanceRange, MaterialId, StaticInstanceBatch, StaticInstanceBatches,
    StaticInstanceOwner,
};
use bytemuck::Zeroable;
use glam::{Affine3A, IVec3, Mat4, Vec3};

use super::cells::{chunk_cell, Chunk3D};
use super::tilemap::Tilemap3D;
use super::tileset::Tileset3D;

/// What every chunk of a tilemap was built from.
#[derive(Clone)]
struct Placement {
    tileset: Arc<Tileset3D>,
    world_from_local: Affine3A,
    cell_size: Vec3,
    tile_anchor: Vec3,
    cast_shadows: bool,
}

impl Placement {
    fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.tileset, &other.tileset)
            && self.world_from_local == other.world_from_local
            && self.cell_size == other.cell_size
            && self.tile_anchor == other.tile_anchor
            && self.cast_shadows == other.cast_shadows
    }
}

#[derive(Clone, Copy)]
struct BuiltChunk {
    /// The owner key, stable for the chunk's life.
    key: u64,
    revision: u64,
    /// Whether the chunk has an entry in [`StaticInstanceBatches`].
    drawn: bool,
}

#[derive(Default)]
struct TilemapBatches {
    placement: Option<Placement>,
    chunks: HashMap<IVec3, BuiltChunk>,
    next_key: u64,
}

/// The chunks each tilemap drew, by the revision they were built at.
#[derive(Default)]
pub struct Tilemap3DRenderCache {
    tilemaps: HashMap<Entity, TilemapBatches>,
}

impl Resource for Tilemap3DRenderCache {}

impl Tilemap3DRenderCache {
    /// The chunk revision `tilemap`'s chunk `key` was last built at, or
    /// `None` when it was never built.
    pub fn built_revision(&self, tilemap: Entity, key: IVec3) -> Option<u64> {
        let chunk = self.tilemaps.get(&tilemap)?.chunks.get(&key)?;
        Some(chunk.revision)
    }

    /// The batch owner of `tilemap`'s chunk `key`, or `None` when the chunk
    /// draws nothing.
    pub fn owner(&self, tilemap: Entity, key: IVec3) -> Option<StaticInstanceOwner> {
        let chunk = self.tilemaps.get(&tilemap)?.chunks.get(&key)?;
        chunk.drawn.then_some(StaticInstanceOwner {
            entity: tilemap,
            key: chunk.key,
        })
    }
}

enum Change {
    Insert(
        StaticInstanceOwner,
        Vec<InstanceData>,
        Vec<StaticInstanceBatch>,
    ),
    Remove(StaticInstanceOwner),
}

/// `PreRender` system: rebuild the batches of every changed chunk of every
/// active [`Tilemap3D`], and drop those of chunks and tilemaps that are gone.
pub fn build_tilemap3d_batches_system(world: &mut World) {
    if world.get_resource::<StaticInstanceBatches>().is_none() {
        return;
    }
    let mut cache = world
        .remove_resource::<Tilemap3DRenderCache>()
        .unwrap_or_default();

    let mut live = Vec::new();
    world.query_each::<Entity, Active, With<Tilemap3D>>(|entity| live.push(entity));
    let mut changes = Vec::new();
    for &entity in &live {
        let state = cache.tilemaps.entry(entity).or_default();
        update_tilemap(world, entity, state, &mut changes);
    }
    let live: HashSet<Entity> = live.into_iter().collect();
    cache.tilemaps.retain(|entity, state| {
        if live.contains(entity) {
            return true;
        }
        changes.extend(
            state
                .chunks
                .values()
                .filter(|chunk| chunk.drawn)
                .map(|chunk| {
                    Change::Remove(StaticInstanceOwner {
                        entity: *entity,
                        key: chunk.key,
                    })
                }),
        );
        false
    });

    if let Some(batches) = world.get_resource_mut::<StaticInstanceBatches>() {
        for change in changes {
            match change {
                Change::Insert(owner, instances, list) => batches.insert(owner, instances, list),
                Change::Remove(owner) => {
                    batches.remove(owner);
                }
            }
        }
    }
    world.insert_resource(cache);
}

fn update_tilemap(
    world: &World,
    entity: Entity,
    state: &mut TilemapBatches,
    changes: &mut Vec<Change>,
) {
    let Some(tilemap) = world.get_component::<Tilemap3D>(entity) else {
        return;
    };
    let server = world.get_resource::<AssetServer>();
    let Some(tileset) = loaded(server.as_deref(), tilemap.tileset()) else {
        return;
    };
    let transform = world
        .get_component::<GlobalTransform3D>(entity)
        .map(|transform| *transform)
        .unwrap_or_default();
    let placement = Placement {
        tileset,
        world_from_local: Affine3A::from_scale_rotation_translation(
            transform.scale,
            transform.rotation,
            transform.position,
        ),
        cell_size: tilemap.cell_size(),
        tile_anchor: tilemap.tile_anchor(),
        cast_shadows: tilemap.cast_shadows(),
    };
    let rebuild_all = !state
        .placement
        .as_ref()
        .is_some_and(|built| built.same_as(&placement));

    let cells = tilemap.cells();
    let keys = cells.chunk_keys();
    let mut all_built = true;
    for &key in &keys {
        let chunk = cells.chunk(key).expect("listed chunk keys exist");
        let built = state.chunks.get(&key).copied();
        if !rebuild_all && built.is_some_and(|built| built.revision == chunk.revision()) {
            continue;
        }
        let Some((instances, batches)) =
            build_chunk(entity, &tilemap, &placement, key, chunk, server.as_deref())
        else {
            all_built = false;
            continue;
        };
        let owner = StaticInstanceOwner {
            entity,
            key: built.map_or_else(
                || {
                    state.next_key += 1;
                    state.next_key
                },
                |built| built.key,
            ),
        };
        let drawn = !batches.is_empty();
        if drawn {
            changes.push(Change::Insert(owner, instances, batches));
        } else if built.is_some_and(|built| built.drawn) {
            changes.push(Change::Remove(owner));
        }
        state.chunks.insert(
            key,
            BuiltChunk {
                key: owner.key,
                revision: chunk.revision(),
                drawn,
            },
        );
    }

    let current: HashSet<IVec3> = keys.into_iter().collect();
    state.chunks.retain(|key, built| {
        let keep = current.contains(key);
        if !keep && built.drawn {
            changes.push(Change::Remove(StaticInstanceOwner {
                entity,
                key: built.key,
            }));
        }
        keep
    });
    // Until every chunk is built under the new placement, keep comparing
    // against the old one so the rest rebuild next frame.
    if all_built {
        state.placement = Some(placement);
    }
}

/// The instances and batches of one chunk, or `None` while a mesh it needs
/// is still loading. A tile id the tileset lacks and a mesh that failed to
/// load draw nothing.
fn build_chunk(
    entity: Entity,
    tilemap: &Tilemap3D,
    placement: &Placement,
    key: IVec3,
    chunk: &Chunk3D,
    server: Option<&AssetServer>,
) -> Option<(Vec<InstanceData>, Vec<StaticInstanceBatch>)> {
    let mut groups: BTreeMap<(u32, usize), Vec<Affine3A>> = BTreeMap::new();
    for &(local, cell) in chunk.cells() {
        let Some(tile) = cell.tile_id().and_then(|id| placement.tileset.tile(id)) else {
            continue;
        };
        let cell_from_tile = placement.world_from_local
            * tilemap.tile_placement(chunk_cell(key, local), cell.orientation());
        for (index, part) in tile.parts.iter().enumerate() {
            groups
                .entry((tile.id, index))
                .or_default()
                .push(cell_from_tile * part.transform);
        }
    }

    let mut instances = Vec::new();
    let mut batches = Vec::new();
    for ((tile_id, index), transforms) in groups {
        let tile = placement
            .tileset
            .tile(tile_id)
            .expect("grouped tiles exist");
        let part = &tile.parts[index];
        let mesh_handle = mesh(server, part.mesh);
        let Some(mesh) = mesh_handle.get() else {
            if matches!(
                mesh_handle.state(),
                HandleState::Failed | HandleState::Missing
            ) {
                continue;
            }
            return None;
        };
        let first = instances.len() as u32;
        let mut bounds: Option<(Vec3, Vec3)> = None;
        for transform in transforms {
            let (min, max) = world_bounds(&mesh.bounds, transform);
            bounds = Some(bounds.map_or((min, max), |(lo, hi)| (lo.min(min), hi.max(max))));
            let center = (min + max) * 0.5;
            instances.push(InstanceData {
                model_matrix: Mat4::from(transform).to_cols_array_2d(),
                bounds_center: center.to_array(),
                bounds_radius: (max - center).length(),
                entity_index: entity.index(),
                ..InstanceData::zeroed()
            });
        }
        let (min, max) = bounds.expect("a group holds at least one instance");
        batches.push(StaticInstanceBatch {
            mesh: mesh_handle,
            material: MaterialId(part.material),
            range: InstanceRange {
                first,
                count: instances.len() as u32 - first,
            },
            bounds: BoundingBox {
                min: min.to_array(),
                max: max.to_array(),
            },
            casts_shadows: placement.cast_shadows && tile.cast_shadows,
        });
    }
    Some((instances, batches))
}

/// The world box around `bounds` under `transform`.
fn world_bounds(bounds: &BoundingBox, transform: Affine3A) -> (Vec3, Vec3) {
    let min = Vec3::from_array(bounds.min);
    let max = Vec3::from_array(bounds.max);
    let center = transform.transform_point3((min + max) * 0.5);
    let half = (max - min) * 0.5;
    let matrix = transform.matrix3;
    let extent = Vec3::new(
        matrix.row(0).abs().dot(half.into()),
        matrix.row(1).abs().dot(half.into()),
        matrix.row(2).abs().dot(half.into()),
    );
    (center - extent, center + extent)
}

fn loaded(server: Option<&AssetServer>, handle: &Handle<Tileset3D>) -> Option<Arc<Tileset3D>> {
    if let Some(tileset) = handle.get() {
        return Some(tileset);
    }
    if handle.id() == AssetId::NIL {
        return None;
    }
    server?.get_handle::<Tileset3D>(handle.id())?.get()
}

fn mesh(server: Option<&AssetServer>, id: AssetId) -> Handle<Mesh> {
    match server {
        Some(server) => server
            .get_handle::<Mesh>(id)
            .unwrap_or_else(|| server.load::<Mesh>(id)),
        None => Handle::new(id),
    }
}
