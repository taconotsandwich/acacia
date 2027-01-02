use crate::engine::Tilemap3DHandles;
use acacia_core::engine::{ToGlam, ToScript};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use acacia_ecs::world::World;
use acacia_ecs::{Active, Component, IncludeInactive, With};
use acacia_loader::AssetServer;
use acacia_physics3d::engine::apply_set_collider_shape;
use acacia_physics3d::{Collider3D, ColliderShape3D, Rigidbody3D};
use glam::{IVec3, Vec3};

use super::merge::{ChunkMesh, build_chunk};
use crate::tilemap::Tilemap3D;
use crate::tileset::{Tileset3D, loaded_tileset};
use acacia_tilemap_core::engine::GridLayout;

/// Marks the collider child that chunk `chunk` of its parent tilemap owns. A
/// clone of the tilemap leaves these children out; the copy builds its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
#[component(clone = skip_entity)]
pub struct ChunkColliderChild {
    pub chunk: IVec3,
}

/// What every chunk collider of a tilemap was built from.
#[derive(Debug, Clone)]
struct CollisionPlacement {
    tileset: Arc<Tileset3D>,
    scale: Vec3,
    cell_size: Vec3,
    tile_anchor: Vec3,
    /// The hexagons of a hexagonal layout, `None` on the square one.
    hexagons: Option<GridLayout>,
    /// The tilemap's own `Collider3D` with its shape left at the default:
    /// the trigger flag, surface, filter, offset, density and contact skin
    /// every chunk collider copies.
    settings: Option<Collider3D>,
}

impl CollisionPlacement {
    fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.tileset, &other.tileset)
            && self.scale == other.scale
            && self.cell_size == other.cell_size
            && self.tile_anchor == other.tile_anchor
            && self.hexagons == other.hexagons
            && self.settings == other.settings
    }
}

#[derive(Debug, Clone, Copy)]
struct BuiltCollider {
    revision: u64,
    /// `None` when the chunk has nothing to collide with.
    child: Option<Entity>,
}

/// The chunk colliders of one tilemap, on the tilemap entity. A clone leaves
/// it off, so the copy builds its own chunk colliders.
#[derive(Debug, Clone, Default, Component)]
#[component(clone = skip)]
pub struct ChunkColliderState {
    placement: Option<CollisionPlacement>,
    chunks: HashMap<IVec3, BuiltCollider>,
}

impl ChunkColliderState {
    /// The revision chunk `chunk` was last built at, or `None` when it was
    /// never built.
    pub fn built_revision(&self, chunk: IVec3) -> Option<u64> {
        self.chunks.get(&chunk).map(|built| built.revision)
    }

    /// The collider child of chunk `chunk`, or `None` when the chunk has
    /// nothing to collide with.
    pub fn child(&self, chunk: IVec3) -> Option<Entity> {
        self.chunks.get(&chunk)?.child
    }
}

/// The `PreRender` set that rebuilds the colliders of changed chunks, after
/// hydration.
pub const GENERATE_TILEMAP3D_COLLIDERS_SET: &str = "GenerateTilemap3DColliders";

/// `PreRender` system: rebuild the collider child of every changed chunk of
/// every active [`Tilemap3D`] with a `Rigidbody3D`. A tilemap that lost its
/// body, was disabled or went inactive loses its chunk colliders.
pub fn generate_tilemap_3d_colliders_system(world: &mut World) {
    let mut candidates = Vec::new();
    world.query_each::<Entity, Active, (With<Tilemap3D>, With<Rigidbody3D>)>(|entity| {
        candidates.push(entity);
    });
    let live: HashSet<Entity> = candidates.iter().copied().collect();
    let mut stale = Vec::new();
    world.query_each::<Entity, IncludeInactive, With<ChunkColliderState>>(|(_, entity)| {
        if !live.contains(&entity) {
            stale.push(entity);
        }
    });
    for entity in stale {
        clear(world, entity);
    }
    for entity in candidates {
        if let Some(plan) = plan(world, entity) {
            apply(world, entity, plan);
        }
    }
}

/// The chunks to rebuild and drop, worked out while the world is shared.
struct Plan {
    placement: CollisionPlacement,
    all_built: bool,
    transform: WorldTransform3D,
    rebuilt: Vec<(IVec3, u64, ChunkMesh)>,
    removed: Vec<IVec3>,
}

fn plan(world: &World, entity: Entity) -> Option<Plan> {
    let tilemap = world.get_component::<Tilemap3D>(entity)?;
    let server = world.get_resource::<AssetServer>();
    let tileset = loaded_tileset(server.as_deref(), tilemap.tileset_handle())?;
    let transform = world
        .get_component::<WorldTransform3D>(entity)
        .map(|transform| *transform)
        .unwrap_or_default();
    let placement = CollisionPlacement {
        tileset,
        scale: transform.scale().to_glam(),
        cell_size: tilemap.cell_size().to_glam(),
        tile_anchor: tilemap.tile_anchor().to_glam(),
        hexagons: tilemap.hexagons(),
        settings: world.get_component::<Collider3D>(entity).map(|collider| {
            let mut settings = collider.clone();
            apply_set_collider_shape(&mut settings, ColliderShape3D::default());
            settings
        }),
    };
    let state = world.get_component::<ChunkColliderState>(entity);
    let rebuild_all = !state
        .as_deref()
        .and_then(|state| state.placement.as_ref())
        .is_some_and(|built| built.same_as(&placement));

    let cells = tilemap.cells();
    let keys = cells.chunk_keys();
    let mut plan = Plan {
        placement,
        all_built: true,
        transform,
        rebuilt: Vec::new(),
        removed: Vec::new(),
    };
    for &key in &keys {
        let chunk = cells.chunk_by_key(key).expect("listed chunk keys exist");
        let built = state.as_deref().and_then(|state| state.built_revision(key));
        if !rebuild_all && built == Some(chunk.revision()) {
            continue;
        }
        let built = build_chunk(
            &tilemap,
            &plan.placement.tileset,
            server.as_deref(),
            transform.scale().to_glam(),
            key,
            chunk,
            |tile| Some(&tile.collision),
        );
        match built {
            Ok(mesh) => plan.rebuilt.push((key, chunk.revision(), mesh)),
            Err(_) => plan.all_built = false,
        }
    }
    if let Some(state) = state.as_deref() {
        let current: HashSet<IVec3> = keys.into_iter().collect();
        plan.removed = state
            .chunks
            .keys()
            .filter(|key| !current.contains(key))
            .copied()
            .collect();
    }
    Some(plan)
}

fn apply(world: &mut World, entity: Entity, plan: Plan) {
    let mut state = world
        .get_component_mut::<ChunkColliderState>(entity)
        .map(|mut state| std::mem::take(&mut *state))
        .unwrap_or_default();
    for key in plan.removed {
        if let Some(child) = state.chunks.remove(&key).and_then(|built| built.child) {
            world.despawn_recursive(child);
        }
    }
    for (key, revision, mesh) in plan.rebuilt {
        if let Some(child) = state.chunks.get(&key).and_then(|built| built.child) {
            world.despawn_recursive(child);
        }
        let child = (!mesh.is_empty()).then(|| spawn_child(world, entity, key, mesh, &plan.placement, plan.transform));
        state.chunks.insert(key, BuiltCollider { revision, child });
    }
    // Until every chunk is built under the new placement, keep comparing
    // against the old one so the rest rebuild next frame.
    if plan.all_built {
        state.placement = Some(plan.placement);
    }
    world.add_component(entity, state);
}

fn spawn_child(
    world: &mut World,
    tilemap: Entity,
    chunk: IVec3,
    mesh: ChunkMesh,
    placement: &CollisionPlacement,
    transform: WorldTransform3D,
) -> Entity {
    let child = world.spawn();
    let shape = ColliderShape3D::mesh(mesh.vertices.to_script(), mesh.indices);
    let mut collider = placement.settings.clone().unwrap_or_default();
    apply_set_collider_shape(&mut collider, shape);
    world.add_component(child, collider);
    world.add_component(child, Transform3D::identity());
    world.add_component(child, transform);
    world.add_component(child, ChunkColliderChild { chunk });
    world.set_parent(child, tilemap);
    child
}

/// Despawn every chunk collider of `entity` and forget its state.
fn clear(world: &mut World, entity: Entity) {
    let children: Vec<Entity> = world
        .get_component::<ChunkColliderState>(entity)
        .map(|state| state.chunks.values().filter_map(|built| built.child).collect())
        .unwrap_or_default();
    for child in children {
        world.despawn_recursive(child);
    }
    world.remove_component::<ChunkColliderState>(entity);
}
