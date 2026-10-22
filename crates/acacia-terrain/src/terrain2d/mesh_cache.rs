use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{Asset, AssetId, Entity};
use acacia_ecs::{Active, Component, World};
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::Sprite;

use super::{ShapeMesh, ShapeMeshSettings, ShapePoint, ShapeProfile, Terrain2D};

#[derive(Debug, Clone, PartialEq)]
struct MeshInputs {
    points_revision: u64,
    points: Vec<ShapePoint>,
    settings: ShapeMeshSettings,
    profile: AssetId,
    world_space_uv: bool,
    color: [f32; 4],
    sort_layer: u8,
    sort_order: i16,
    update_collider: bool,
    collider_detail: u32,
    collider_offset: f32,
}

impl MeshInputs {
    fn of(terrain: &Terrain2D) -> Self {
        Self {
            points_revision: terrain.revision(),
            points: terrain.points().to_vec(),
            settings: terrain.mesh_settings(),
            profile: terrain.profile.id(),
            world_space_uv: terrain.world_space_uv,
            color: terrain.color,
            sort_layer: terrain.sort_layer,
            sort_order: terrain.sort_order,
            update_collider: terrain.update_collider,
            collider_detail: terrain.collider_detail,
            collider_offset: terrain.collider_offset,
        }
    }
}

#[derive(Debug, Clone, Component)]
pub struct ShapeMeshCache {
    pub mesh: ShapeMesh,
    pub revision: u64,
    inputs: MeshInputs,
    pub(super) profile: Option<Arc<ShapeProfile>>,
    pub(super) sprites: HashMap<AssetId, Arc<Sprite>>,
}

pub fn rebuild_terrain2d_mesh_system(world: &mut World) {
    let mut candidates = Vec::new();
    world.query_each::<(Entity, &Terrain2D), Active, ()>(|(entity, terrain)| {
        candidates.push((entity, terrain.clone()));
    });
    for (entity, mut terrain) in candidates {
        if terrain.validate().is_err() {
            continue;
        }
        let server = world.get_resource::<AssetServer>();
        let profile = if terrain.profile.id() == AssetId::NIL {
            None
        } else {
            terrain.profile = canonical_handle(server.as_deref(), &terrain.profile);
            let Some(loaded) = terrain.profile.get() else {
                continue;
            };
            Some(loaded)
        };
        let Some(sprites) = loaded_sprites(server.as_deref(), profile.as_deref()) else {
            continue;
        };
        drop(server);

        let inputs = MeshInputs::of(&terrain);
        let previous = world.get_component::<ShapeMeshCache>(entity);
        if previous.as_deref().is_some_and(|cache| {
            cache.inputs == inputs
                && same_profile(cache.profile.as_ref(), profile.as_ref())
                && same_sprites(&cache.sprites, &sprites)
        }) {
            let bounds = previous.as_deref().expect("cache matched").mesh.bounds;
            drop(previous);
            if terrain.bounds != bounds {
                terrain.bounds = bounds;
                world.add_component(entity, terrain);
            }
            continue;
        }
        let revision = previous
            .as_deref()
            .map_or(1, |cache| cache.revision.wrapping_add(1));
        drop(previous);
        let mesh = profile
            .as_deref()
            .map_or_else(ShapeMesh::default, |profile| {
                ShapeMesh::build(terrain.points(), &inputs.settings, profile, |id| {
                    sprites.get(&id).map(Arc::as_ref)
                })
            });
        terrain.bounds = mesh.bounds;
        world.add_component(entity, terrain);
        world.add_component(
            entity,
            ShapeMeshCache {
                mesh,
                revision,
                inputs,
                profile,
                sprites,
            },
        );
    }
}

fn canonical_handle<T: Asset>(server: Option<&AssetServer>, handle: &Handle<T>) -> Handle<T> {
    if handle.get().is_some() {
        return handle.clone();
    }
    server.map_or_else(
        || handle.clone(),
        |server| {
            server
                .get_handle(handle.id())
                .unwrap_or_else(|| server.load(handle.id()))
        },
    )
}

fn loaded_sprites(
    server: Option<&AssetServer>,
    profile: Option<&ShapeProfile>,
) -> Option<HashMap<AssetId, Arc<Sprite>>> {
    let mut sprites = HashMap::new();
    let Some(profile) = profile else {
        return Some(sprites);
    };
    for handle in profile
        .angle_ranges
        .iter()
        .flat_map(|range| &range.sprites)
        .chain(profile.corners.iter().map(|corner| &corner.sprite))
    {
        if let std::collections::hash_map::Entry::Vacant(entry) = sprites.entry(handle.id()) {
            entry.insert(canonical_handle(server, handle).get()?);
        }
    }
    Some(sprites)
}

fn same_profile(a: Option<&Arc<ShapeProfile>>, b: Option<&Arc<ShapeProfile>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

fn same_sprites(a: &HashMap<AssetId, Arc<Sprite>>, b: &HashMap<AssetId, Arc<Sprite>>) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(id, sprite)| b.get(id).is_some_and(|other| Arc::ptr_eq(sprite, other)))
}

#[cfg(test)]
#[path = "../tests/terrain2d_cache/mod.rs"]
mod tests;
