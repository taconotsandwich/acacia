//! Tilemap3D navigation: maintains a [`NavMeshSource3D`] component on each
//! active [`Tilemap3D`], holding one triangle surface per chunk and navigation
//! area in tilemap-local space.

use crate::engine::Tilemap3DHandles;
use acacia_core::engine::ToGlam;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acacia_core::{AssetState, Entity};
use acacia_ecs::world::World;
use acacia_ecs::{Active, Component, IncludeInactive, With};
use acacia_loader::AssetServer;
use acacia_navigation3d::{NavMeshSource3D, SourceSurface3D};
use glam::{IVec3, Vec3};

use super::cells::TileData3D;
use super::collision::merge::{ChunkMesh, build_chunk};
use super::hydration::Tilemap3DHydrationState;
use super::tilemap::Tilemap3D;
use super::tileset::{TileCollision3D, TileDef3D, TileNavigationSource3D, Tileset3D, loaded_tileset};
use acacia_tilemap_core::engine::GridLayout;

/// The `PreRender` set that updates [`NavMeshSource3D`] on active 3D tilemaps,
/// after hydration.
pub const GENERATE_TILEMAP3D_NAVIGATION_SET: &str = "GenerateTilemap3DNavigation";

const TILEMAP3D_PENDING_PROVIDER: &str = "tilemap3d";

/// What a tile with `navigation = "mesh"` bakes: its render meshes, the way
/// collision takes them for `TileCollision3D::Mesh(None)`.
static RENDER_MESHES: TileCollision3D = TileCollision3D::Mesh(None);

type ChunkKeyTuple = (i32, i32, i32);

#[derive(Clone, Debug)]
struct NavigationPlacement3D {
    tileset: Arc<Tileset3D>,
    cell_size: Vec3,
    tile_anchor: Vec3,
    hexagons: Option<GridLayout>,
}

impl NavigationPlacement3D {
    fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.tileset, &other.tileset)
            && self.cell_size == other.cell_size
            && self.tile_anchor == other.tile_anchor
            && self.hexagons == other.hexagons
    }
}

#[derive(Clone, Debug)]
struct BuiltNavChunk {
    revision: u64,
    surfaces: Vec<SourceSurface3D>,
}

/// Cached per-chunk navigation triangles of a [`Tilemap3D`]. A clone leaves it
/// off so the copy builds its own [`NavMeshSource3D`].
#[derive(Clone, Debug, Default, Component)]
#[component(clone = skip)]
pub(crate) struct Tilemap3DNavigationSourceState {
    placement: Option<NavigationPlacement3D>,
    chunks: BTreeMap<ChunkKeyTuple, BuiltNavChunk>,
}

pub(crate) fn register_components(world: &mut World) {
    world.register_component::<NavMeshSource3D>("NavMeshSource3D");
    world.register_component::<Tilemap3DNavigationSourceState>("Tilemap3DNavigationSourceState");
}

pub fn tilemap_3d_navigation_sources_system(world: &mut World) {
    let mut entities = Vec::new();
    world.query_each::<Entity, IncludeInactive, With<Tilemap3D>>(|(_, entity)| entities.push(entity));
    world.query_each::<Entity, IncludeInactive, With<Tilemap3DNavigationSourceState>>(|(_, entity)| {
        entities.push(entity);
    });
    entities.sort_unstable();
    entities.dedup();
    let mut pending_surfaces = BTreeSet::new();
    for entity in entities {
        if update_source(world, entity)
            && let Some(surface) = acacia_navigation3d::engine::owning_nav_surface_3d(world, entity)
        {
            pending_surfaces.insert(surface);
        }
    }
    acacia_navigation3d::engine::set_pending_nav_surfaces_3d(world, TILEMAP3D_PENDING_PROVIDER, pending_surfaces);
}

struct Plan {
    placement: NavigationPlacement3D,
    rebuild_all: bool,
    all_built: bool,
    rebuilt: Vec<(ChunkKeyTuple, u64, Vec<SourceSurface3D>)>,
    removed: Vec<ChunkKeyTuple>,
}

enum PlanOutcome {
    Wait,
    NoChange,
    Apply(Plan),
}

fn tile_data_is_pending(world: &World, entity: Entity, tilemap: &Tilemap3D, server: Option<&AssetServer>) -> bool {
    let handle = tilemap.tile_data_handle();
    let id = handle.id();
    if id == acacia_core::AssetId::NIL || matches!(handle.state(), AssetState::Failed | AssetState::Missing) {
        return false;
    }
    if world
        .get_component::<Tilemap3DHydrationState>(entity)
        .is_some_and(|state| state.tile_data == id)
    {
        return false;
    }
    if handle.get().is_some() {
        return false;
    }
    if let Some(server_handle) = server.and_then(|s| s.get_handle::<TileData3D>(id)) {
        return server_handle.get().is_none()
            && !matches!(server_handle.state(), AssetState::Failed | AssetState::Missing);
    }
    true
}

fn update_source(world: &mut World, entity: Entity) -> bool {
    enum Outcome {
        Clear,
        Wait,
        NoChange,
        Apply(Plan),
    }

    let (outcome, data_pending) = {
        let Some(query) = world.query_one::<&Tilemap3D, Active, ()>(entity) else {
            clear_source(world, entity);
            return false;
        };
        let tilemap = query.get();
        let server = world.get_resource::<AssetServer>();
        let data_pending = tile_data_is_pending(world, entity, tilemap, server.as_deref());
        let handle = tilemap.tileset_handle();
        let outcome = if handle.id() == acacia_core::AssetId::NIL
            || matches!(handle.state(), AssetState::Failed | AssetState::Missing)
        {
            Outcome::Clear
        } else {
            match loaded_tileset(server.as_deref(), handle) {
                None => Outcome::Wait,
                Some(tileset) => match plan_update(world, entity, tilemap, tileset, server.as_deref()) {
                    PlanOutcome::Wait => Outcome::Wait,
                    PlanOutcome::NoChange => Outcome::NoChange,
                    PlanOutcome::Apply(plan) => Outcome::Apply(plan),
                },
            }
        };
        (outcome, data_pending)
    };

    match outcome {
        Outcome::Clear => {
            clear_source(world, entity);
            data_pending
        }
        Outcome::Wait => true,
        Outcome::NoChange => data_pending,
        Outcome::Apply(plan) => {
            let pending = data_pending || !plan.all_built;
            apply_plan(world, entity, plan);
            pending
        }
    }
}

fn plan_update(
    world: &World,
    entity: Entity,
    tilemap: &Tilemap3D,
    tileset: Arc<Tileset3D>,
    server: Option<&AssetServer>,
) -> PlanOutcome {
    let placement = NavigationPlacement3D {
        tileset,
        cell_size: tilemap.cell_size().to_glam(),
        tile_anchor: tilemap.tile_anchor().to_glam(),
        hexagons: tilemap.hexagons(),
    };
    let state = world.get_component::<Tilemap3DNavigationSourceState>(entity);
    let has_source = world.get_component::<NavMeshSource3D>(entity).is_some();
    let rebuild_all = !state
        .as_deref()
        .and_then(|state| state.placement.as_ref())
        .is_some_and(|built| built.same_as(&placement));

    let cells = tilemap.cells();
    let keys = cells.chunk_keys();
    let current_tuples: BTreeSet<ChunkKeyTuple> = keys.iter().map(|key| key_tuple(*key)).collect();
    let removed: Vec<ChunkKeyTuple> = state
        .as_deref()
        .map(|state| {
            state
                .chunks
                .keys()
                .filter(|key| !current_tuples.contains(key))
                .copied()
                .collect()
        })
        .unwrap_or_default();

    let mut all_built = true;
    let mut rebuilt = Vec::new();
    for key in keys {
        let tuple = key_tuple(key);
        let chunk = cells.chunk_by_key(key).expect("listed chunk keys exist");
        let built_rev = state
            .as_deref()
            .and_then(|state| state.chunks.get(&tuple).map(|built| built.revision));
        if !rebuild_all && built_rev == Some(chunk.revision()) {
            continue;
        }
        let areas: BTreeSet<Option<u8>> = chunk
            .cells()
            .iter()
            .filter_map(|(_, value)| value.tile_id().and_then(|id| placement.tileset.tile_by_id(id)))
            .filter(|tile| tile.navigation != TileNavigationSource3D::None)
            .map(|tile| tile.navigation_area)
            .collect();
        let built: Result<Vec<_>, _> = areas
            .into_iter()
            .map(|area| {
                build_chunk(tilemap, &placement.tileset, server, Vec3::ONE, key, chunk, |tile| {
                    navigation_shape(tile, area)
                })
                .map(|mesh| (area, mesh))
            })
            .collect();
        match built {
            Ok(built) => {
                let surfaces = built
                    .into_iter()
                    .filter(|(_, mesh)| !mesh.is_empty())
                    .map(|(area, mesh)| source_surface(mesh, area))
                    .collect();
                rebuilt.push((tuple, chunk.revision(), surfaces));
            }
            Err(_) => {
                // Wait quietly for pending tile meshes without logging every tick.
                if rebuild_all {
                    return PlanOutcome::Wait;
                }
                all_built = false;
            }
        }
    }

    if rebuilt.is_empty() && removed.is_empty() {
        if !all_built {
            return PlanOutcome::Wait;
        }
        if has_source && !rebuild_all {
            return PlanOutcome::NoChange;
        }
    }

    PlanOutcome::Apply(Plan {
        placement,
        rebuild_all,
        all_built,
        rebuilt,
        removed,
    })
}

fn apply_plan(world: &mut World, entity: Entity, plan: Plan) {
    let mut state = world
        .get_component_mut::<Tilemap3DNavigationSourceState>(entity)
        .map(|mut state| std::mem::take(&mut *state))
        .unwrap_or_default();
    if plan.rebuild_all && plan.all_built {
        state.chunks.clear();
    } else {
        for key in plan.removed {
            state.chunks.remove(&key);
        }
    }
    for (key, revision, surfaces) in plan.rebuilt {
        state.chunks.insert(key, BuiltNavChunk { revision, surfaces });
    }
    if plan.all_built {
        state.placement = Some(plan.placement);
    }
    let surfaces = state
        .chunks
        .values()
        .flat_map(|chunk| chunk.surfaces.iter().cloned())
        .collect();
    world.add_component(entity, NavMeshSource3D { surfaces });
    world.add_component(entity, state);
}

fn clear_source(world: &mut World, entity: Entity) {
    if world.get_component::<Tilemap3DNavigationSourceState>(entity).is_some()
        || world.get_component::<NavMeshSource3D>(entity).is_some()
    {
        world.remove_component::<NavMeshSource3D>(entity);
        world.remove_component::<Tilemap3DNavigationSourceState>(entity);
    }
}

const fn key_tuple(key: IVec3) -> ChunkKeyTuple {
    (key.x, key.y, key.z)
}

/// What `tile` bakes into the surface of area `area`: `None` when it bakes
/// into another area or nothing at all.
fn navigation_shape(tile: &TileDef3D, area: Option<u8>) -> Option<&TileCollision3D> {
    if tile.navigation_area != area {
        return None;
    }
    match tile.navigation {
        TileNavigationSource3D::None => None,
        TileNavigationSource3D::Collision => Some(&tile.collision),
        TileNavigationSource3D::Mesh => Some(&RENDER_MESHES),
    }
}

/// One chunk area's triangles in tilemap-local space.
fn source_surface(mesh: ChunkMesh, area: Option<u8>) -> SourceSurface3D {
    SourceSurface3D {
        vertices: mesh.vertices,
        indices: mesh.indices.into_iter().flatten().collect(),
        area,
    }
}
