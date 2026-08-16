use std::collections::{HashMap, HashSet};

use acacia_core::{AssetId, Entity};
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
    let pending: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<MeshFilter3D>()
        .iter()
        .filter_map(|(entity, filter)| {
            let id = filter.mesh.id();
            if id == AssetId::NIL || filter.mesh.get().is_some() {
                None
            } else {
                Some((*entity, id))
            }
        })
        .collect();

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
    let targets: Vec<(Entity, AssetId, bool)> = world
        .iter_all_instances::<MeshFilter3D>()
        .iter()
        .filter_map(|(entity, filter)| {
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
            (base_changed || lod_changed).then_some((*entity, base_id, base_changed))
        })
        .collect();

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
                .and_then(|filter| filter.mesh.get())
                .map(|mesh| (*mesh).clone()),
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
    let targets: Vec<(Entity, bool, Vec<usize>)> = world
        .iter_all_instances::<MeshFilter3D>()
        .iter()
        .filter_map(|(entity, filter)| {
            let base_removed = removed.contains(&filter.mesh.id());
            let lods: Vec<usize> = filter
                .lod_meshes
                .iter()
                .enumerate()
                .filter_map(|(index, handle)| removed.contains(&handle.id()).then_some(index))
                .collect();
            (base_removed || !lods.is_empty()).then_some((*entity, base_removed, lods))
        })
        .collect();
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
mod tests {
    use super::*;
    use acacia_mesh::{cube_mesh, encode_mesh, encode_mesh_with_lod_refs, plane_mesh, sphere_mesh};
    use std::cell::RefCell;

    #[test]
    fn material_hydration_is_split_from_mesh_hydration() {
        let assets_src = include_str!("assets.rs");
        let material_src = include_str!("assets/material.rs");
        let material_module = format!(
            "{}{}",
            "#[path = \"assets/", "material.rs\"]\nmod material;"
        );
        let material_export = format!("{}{}", "pub use material::", "hydrate_material_assets;");
        let mesh_entrypoint = format!("{}{}", "pub fn hydrate_", "mesh_assets(");

        assert!(
            assets_src.contains(&material_module),
            "viewport world assets must load material hydration through a focused module"
        );
        assert!(
            assets_src.contains(&material_export),
            "viewport world assets must preserve the existing material hydration export"
        );
        for helper in [
            "hydrate_material_assets",
            "hydrate_material_textures",
            "decode_texture",
            "material_texture_handles",
            "insert_material_from_bytes",
            "material_type_header",
        ] {
            assert!(
                !assets_src.contains(&format!("fn {helper}(")),
                "mesh asset hydration module must not own material helper `{helper}`"
            );
            assert!(
                material_src.contains(&format!("fn {helper}(")),
                "material asset hydration module must own helper `{helper}`"
            );
        }
        assert!(
            assets_src.contains(&mesh_entrypoint),
            "mesh hydration stays in the viewport world asset entrypoint"
        );
    }

    #[test]
    fn hydrates_and_reloads_external_lod_subassets() {
        let base_id = AssetId::new();
        let lod_id = AssetId::subasset(base_id, "lod/0");
        let base = cube_mesh();
        let first_lod = plane_mesh();
        let second_lod = sphere_mesh(8, 4);
        let cache = RefCell::new(HashMap::from([
            (base_id, encode_mesh_with_lod_refs(&base, &[0.5])),
            (lod_id, encode_mesh(&first_lod)),
        ]));

        let mut world = World::new();
        world.register_component::<MeshFilter3D>("MeshFilter3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            MeshFilter3D {
                mesh: Handle::new(base_id),
                lod_meshes: Vec::new(),
            },
        );

        assert_eq!(
            hydrate_mesh_assets(&mut world, |id| cache.borrow().get(&id).cloned()),
            1
        );
        let filter = world.get_component::<MeshFilter3D>(entity).unwrap();
        assert_eq!(filter.lod_meshes.len(), 1);
        assert_eq!(filter.lod_meshes[0].id(), lod_id);
        assert_eq!(
            filter.lod_meshes[0].get().unwrap().vertex_count(),
            first_lod.vertex_count()
        );

        cache.borrow_mut().insert(lod_id, encode_mesh(&second_lod));
        let changed = HashSet::from([base_id, lod_id]);
        assert_eq!(
            rehydrate_mesh_assets(&mut world, &changed, |id| {
                cache.borrow().get(&id).cloned()
            }),
            1
        );

        let filter = world.get_component::<MeshFilter3D>(entity).unwrap();
        assert_eq!(filter.lod_meshes.len(), 1);
        assert_eq!(
            filter.lod_meshes[0].get().unwrap().vertex_count(),
            second_lod.vertex_count()
        );
    }
}
