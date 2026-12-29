use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_loader::{ArtifactReader, AssetLoader, Handle, LoadContext};
use acacia_mesh::{Mesh, MeshLoader};
use acacia_render3d::InstancedMeshRenderer;
use acacia_render3d::components::MeshFilter;
use acacia_render3d::engine::{
    instanced_mesh_renderer_handle, instanced_mesh_renderer_set_handle, mesh_filter_handle, mesh_filter_lod_meshes,
    mesh_filter_lod_meshes_mut, mesh_filter_set_handle, mesh_filter_set_lod_meshes,
};

/// Load the mesh of each `MeshFilter` and `InstancedMeshRenderer` not loaded yet
/// from what `artifacts` reads, with LOD subassets on `MeshFilter`, and answer
/// how many loaded. A mesh that does not decode is handed back to `artifacts`
/// and stays unloaded.
pub fn hydrate_mesh_assets(world: &mut World, artifacts: &dyn ArtifactReader) -> usize {
    let mut pending = Vec::new();
    world.for_each_instance::<MeshFilter>(IncludeInactive, |entity, filter| {
        let id = mesh_filter_handle(filter).id();
        if id != AssetId::NIL && mesh_filter_handle(filter).get().is_none() {
            pending.push((entity, id));
        }
    });

    let mut instanced_pending = Vec::new();
    world.for_each_instance::<InstancedMeshRenderer>(IncludeInactive, |entity, renderer| {
        let id = instanced_mesh_renderer_handle(renderer).id();
        if id != AssetId::NIL && instanced_mesh_renderer_handle(renderer).get().is_none() {
            instanced_pending.push((entity, id));
        }
    });

    let mut loaded = 0;
    for (entity, asset_id) in pending {
        let Some(mesh) = decode_mesh(asset_id, artifacts) else {
            continue;
        };
        let lod_meshes = hydrate_lod_handles(asset_id, &mesh, artifacts);
        if let Some(mut filter) = world.get_component_mut::<MeshFilter>(entity) {
            if replace_mesh_handle(&mut filter, asset_id, mesh) {
                loaded += 1;
            }
            mesh_filter_set_lod_meshes(&mut filter, lod_meshes);
        }
    }
    for (entity, asset_id) in instanced_pending {
        let Some(mesh) = decode_mesh(asset_id, artifacts) else {
            continue;
        };
        if let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity)
            && replace_instanced_mesh_handle(&mut renderer, asset_id, mesh)
        {
            loaded += 1;
        }
    }
    loaded
}

/// Load again the meshes in `changed`, and the LOD subassets among them, from
/// what `artifacts` reads, and answer how many loaded. One that no longer
/// reads or decodes goes missing.
pub fn rehydrate_mesh_assets(world: &mut World, changed: &HashSet<AssetId>, artifacts: &dyn ArtifactReader) -> usize {
    let mut targets = Vec::new();
    world.for_each_instance::<MeshFilter>(IncludeInactive, |entity, filter| {
        let base_id = mesh_filter_handle(filter).id();
        let base_changed = changed.contains(&base_id);
        let lod_changed = mesh_filter_lod_meshes(filter)
            .iter()
            .any(|handle| changed.contains(&handle.id()))
            || mesh_filter_handle(filter).get().is_some_and(|mesh| {
                (0..acacia_mesh::engine::lods(&mesh).len())
                    .any(|index| changed.contains(&AssetId::subasset(base_id, &format!("lod/{index}"))))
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
                .or_insert_with(|| decode_mesh(asset_id, artifacts))
                .clone()
        });

        let base_mesh = match refreshed_base {
            Some(Some(mesh)) => Some(mesh),
            Some(None) => None,
            None => world
                .get_component::<MeshFilter>(entity)
                .and_then(|filter| mesh_filter_handle(&filter).get().map(|mesh| (*mesh).clone())),
        };
        let Some(mut filter) = world.get_component_mut::<MeshFilter>(entity) else {
            continue;
        };
        let Some(mesh) = base_mesh else {
            acacia_loader::engine::handle_set_missing(mesh_filter_handle(&filter));
            for handle in mesh_filter_lod_meshes(&filter) {
                acacia_loader::engine::handle_set_missing(handle);
            }
            mesh_filter_lod_meshes_mut(&mut filter).clear();
            continue;
        };

        if base_changed && replace_mesh_handle(&mut filter, asset_id, mesh.clone()) {
            loaded += 1;
        }
        let changed_lod_loaded = acacia_mesh::engine::lods(&mesh).iter().enumerate().any(|(index, _)| {
            let id = AssetId::subasset(asset_id, &format!("lod/{index}"));
            changed.contains(&id) && decode_mesh(id, artifacts).is_some()
        });
        mesh_filter_set_lod_meshes(&mut filter, hydrate_lod_handles(asset_id, &mesh, artifacts));
        if !base_changed && changed_lod_loaded {
            loaded += 1;
        }
    }

    let mut instanced_targets = Vec::new();
    world.for_each_instance::<InstancedMeshRenderer>(IncludeInactive, |entity, renderer| {
        let id = instanced_mesh_renderer_handle(renderer).id();
        if changed.contains(&id) {
            instanced_targets.push((entity, id));
        }
    });
    for (entity, asset_id) in instanced_targets {
        let refreshed = decoded
            .entry(asset_id)
            .or_insert_with(|| decode_mesh(asset_id, artifacts))
            .clone();
        let Some(mut renderer) = world.get_component_mut::<InstancedMeshRenderer>(entity) else {
            continue;
        };
        let Some(mesh) = refreshed else {
            acacia_loader::engine::handle_set_missing(instanced_mesh_renderer_handle(&renderer));
            continue;
        };
        if replace_instanced_mesh_handle(&mut renderer, asset_id, mesh) {
            loaded += 1;
        }
    }
    loaded
}

pub fn remove_mesh_assets(world: &mut World, removed: &HashSet<AssetId>) -> usize {
    let mut targets = Vec::new();
    world.for_each_instance::<MeshFilter>(IncludeInactive, |entity, filter| {
        let base_removed = removed.contains(&mesh_filter_handle(filter).id());
        let lods: Vec<usize> = mesh_filter_lod_meshes(filter)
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
        if let Some(mut filter) = world.get_component_mut::<MeshFilter>(entity) {
            if base_removed {
                acacia_loader::engine::handle_set_missing(mesh_filter_handle(&filter));
                removed_handles += 1;
                for handle in mesh_filter_lod_meshes(&filter) {
                    acacia_loader::engine::handle_set_missing(handle);
                }
                mesh_filter_lod_meshes_mut(&mut filter).clear();
                continue;
            }
            for index in lods {
                if let Some(handle) = mesh_filter_lod_meshes(&filter).get(index) {
                    acacia_loader::engine::handle_set_missing(handle);
                    removed_handles += 1;
                }
            }
        }
    }
    let mut instanced_targets = Vec::new();
    world.for_each_instance::<InstancedMeshRenderer>(IncludeInactive, |entity, renderer| {
        if removed.contains(&instanced_mesh_renderer_handle(renderer).id()) {
            instanced_targets.push(entity);
        }
    });
    for entity in instanced_targets {
        if let Some(renderer) = world.get_component::<InstancedMeshRenderer>(entity) {
            acacia_loader::engine::handle_set_missing(instanced_mesh_renderer_handle(&renderer));
            removed_handles += 1;
        }
    }
    removed_handles
}

fn decode_mesh(asset_id: AssetId, artifacts: &dyn ArtifactReader) -> Option<Mesh> {
    let bytes = artifacts.read(asset_id)?;
    let mut ctx = LoadContext::new(asset_id);
    MeshLoader
        .load(&bytes, &mut ctx)
        .inspect_err(|error| artifacts.undecodable(asset_id, error.to_string()))
        .ok()
}

fn hydrate_lod_handles(base_id: AssetId, base: &Mesh, artifacts: &dyn ArtifactReader) -> Vec<Handle<Mesh>> {
    acacia_mesh::engine::lods(base)
        .iter()
        .enumerate()
        .map(|(index, level)| {
            let id = AssetId::subasset(base_id, &format!("lod/{index}"));
            let mesh =
                decode_mesh(id, artifacts).or_else(|| (level.mesh.vertex_count() > 0).then(|| level.mesh.clone()));
            match mesh {
                Some(mesh) => loaded_mesh_handle(id, mesh),
                None => Handle::new(id),
            }
        })
        .collect()
}

fn loaded_mesh_handle(asset_id: AssetId, mesh: Mesh) -> Handle<Mesh> {
    let handle = Handle::new(asset_id);
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}

fn replace_mesh_handle(filter: &mut MeshFilter, asset_id: AssetId, mesh: Mesh) -> bool {
    if mesh_filter_handle(filter).id() == asset_id
        && acacia_loader::engine::handle_reload_with(mesh_filter_handle(filter), mesh.clone())
    {
        return true;
    }
    let replacement = loaded_mesh_handle(asset_id, mesh);
    let loaded = replacement.get().is_some();
    mesh_filter_set_handle(filter, replacement);
    loaded
}

fn replace_instanced_mesh_handle(renderer: &mut InstancedMeshRenderer, asset_id: AssetId, mesh: Mesh) -> bool {
    if instanced_mesh_renderer_handle(renderer).id() == asset_id
        && acacia_loader::engine::handle_reload_with(instanced_mesh_renderer_handle(renderer), mesh.clone())
    {
        return true;
    }
    let replacement = loaded_mesh_handle(asset_id, mesh);
    let loaded = replacement.get().is_some();
    instanced_mesh_renderer_set_handle(renderer, replacement);
    loaded
}

#[cfg(test)]
#[path = "tests/mesh.rs"]
mod tests;
