use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::{AssetLoader, Handle, LoadContext};
use acacia_mesh::{Mesh, MeshLoader};
use acacia_render3d::components::MeshFilter3D;

#[cfg(feature = "editor-package-acacia-animation3d")]
#[path = "assets/animation.rs"]
mod animation;
#[path = "assets/material.rs"]
mod material;

#[cfg(feature = "editor-package-acacia-animation3d")]
pub use animation::{hydrate_animation_assets, refresh_animation_assets};
pub use material::clear_direct_hydrated_material_assets;
pub use material::hydrate_material_assets;

pub fn hydrate_mesh_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let mut pending = Vec::new();
    world.for_each_instance::<MeshFilter3D>(|entity, filter| {
        let id = filter.mesh.id();
        if id != AssetId::NIL && filter.mesh.get().is_none() {
            pending.push((entity, id));
        }
    });

    let mut loaded = 0;
    for (entity, asset_id) in pending {
        let Some(mesh) = decode_mesh(asset_id, &resolve) else {
            continue;
        };
        let lod_meshes = hydrate_lod_handles(asset_id, &mesh, &resolve);
        if let Some(filter) = world.get_component_mut::<MeshFilter3D>(entity) {
            if replace_mesh_handle(&mut filter.mesh, asset_id, mesh) {
                loaded += 1;
            }
            filter.lod_meshes = lod_meshes;
        }
    }
    loaded
}

pub fn rehydrate_mesh_assets(
    world: &mut World,
    changed: &HashSet<AssetId>,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let mut targets = Vec::new();
    world.for_each_instance::<MeshFilter3D>(|entity, filter| {
        let base_id = filter.mesh.id();
        let base_changed = changed.contains(&base_id);
        let lod_changed = filter
            .lod_meshes
            .iter()
            .any(|handle| changed.contains(&handle.id()))
            || filter.mesh.get().is_some_and(|mesh| {
                (0..mesh.lods.len()).any(|index| {
                    changed.contains(&AssetId::subasset(base_id, &format!("lod/{index}")))
                })
            });
        if base_changed || lod_changed {
            targets.push((entity, base_id, base_changed));
        }
    });

    let mut decoded: HashMap<AssetId, Option<Mesh>> = HashMap::new();
    let mut loaded = 0;
    for (entity, asset_id, base_changed) in targets {
        let refreshed_base = base_changed.then(|| {
            decoded
                .entry(asset_id)
                .or_insert_with(|| decode_mesh(asset_id, &resolve))
                .clone()
        });

        let base_mesh = match refreshed_base {
            Some(Some(mesh)) => Some(mesh),
            Some(None) => None,
            None => world
                .get_component::<MeshFilter3D>(entity)
                .and_then(|filter| filter.mesh.get().map(|mesh| (*mesh).clone())),
        };
        let Some(filter) = world.get_component_mut::<MeshFilter3D>(entity) else {
            continue;
        };
        let Some(mesh) = base_mesh else {
            filter.mesh.set_missing();
            for handle in &filter.lod_meshes {
                handle.set_missing();
            }
            filter.lod_meshes.clear();
            continue;
        };

        if base_changed && replace_mesh_handle(&mut filter.mesh, asset_id, mesh.clone()) {
            loaded += 1;
        }
        let changed_lod_loaded = mesh.lods.iter().enumerate().any(|(index, _)| {
            let id = AssetId::subasset(asset_id, &format!("lod/{index}"));
            changed.contains(&id) && decode_mesh(id, &resolve).is_some()
        });
        filter.lod_meshes = hydrate_lod_handles(asset_id, &mesh, &resolve);
        if !base_changed && changed_lod_loaded {
            loaded += 1;
        }
    }
    loaded
}

pub fn remove_mesh_assets(world: &mut World, removed: &HashSet<AssetId>) -> usize {
    let mut targets = Vec::new();
    world.for_each_instance::<MeshFilter3D>(|entity, filter| {
        let base_removed = removed.contains(&filter.mesh.id());
        let lods: Vec<usize> = filter
            .lod_meshes
            .iter()
            .enumerate()
            .filter_map(|(index, handle)| removed.contains(&handle.id()).then_some(index))
            .collect();
        if base_removed || !lods.is_empty() {
            targets.push((entity, base_removed, lods));
        }
    });
    let mut removed_handles = 0;
    for (entity, base_removed, lods) in targets {
        if let Some(filter) = world.get_component_mut::<MeshFilter3D>(entity) {
            if base_removed {
                filter.mesh.set_missing();
                removed_handles += 1;
                for handle in &filter.lod_meshes {
                    handle.set_missing();
                }
                filter.lod_meshes.clear();
                continue;
            }
            for index in lods {
                if let Some(handle) = filter.lod_meshes.get(index) {
                    handle.set_missing();
                    removed_handles += 1;
                }
            }
        }
    }
    removed_handles
}

fn decode_mesh(asset_id: AssetId, resolve: &impl Fn(AssetId) -> Option<Vec<u8>>) -> Option<Mesh> {
    let bytes = resolve(asset_id)?;
    let mut ctx = LoadContext::new(asset_id);
    MeshLoader.load(&bytes, &mut ctx).ok()
}

fn hydrate_lod_handles(
    base_id: AssetId,
    base: &Mesh,
    resolve: &impl Fn(AssetId) -> Option<Vec<u8>>,
) -> Vec<Handle<Mesh>> {
    base.lods
        .iter()
        .enumerate()
        .map(|(index, level)| {
            let id = AssetId::subasset(base_id, &format!("lod/{index}"));
            let mesh = decode_mesh(id, resolve)
                .or_else(|| (level.mesh.vertex_count() > 0).then(|| level.mesh.clone()));
            match mesh {
                Some(mesh) => loaded_mesh_handle(id, mesh),
                None => Handle::new(id),
            }
        })
        .collect()
}

fn loaded_mesh_handle(asset_id: AssetId, mesh: Mesh) -> Handle<Mesh> {
    let handle = Handle::new(asset_id);
    handle.set_loading();
    handle.set_loaded(mesh);
    handle
}

fn replace_mesh_handle(handle: &mut Handle<Mesh>, asset_id: AssetId, mesh: Mesh) -> bool {
    if handle.id() == asset_id && handle.reload_with(mesh.clone()) {
        return true;
    }
    let replacement = loaded_mesh_handle(asset_id, mesh);
    let loaded = replacement.get().is_some();
    *handle = replacement;
    loaded
}

#[cfg(test)]
#[path = "../tests/viewport_world/assets/mod.rs"]
mod tests;
