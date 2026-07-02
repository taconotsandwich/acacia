use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_mesh::MeshLoader;
use acacia_render::components::MeshFilter;

#[path = "assets/material.rs"]
mod material;

pub use material::hydrate_material_assets;

pub fn hydrate_mesh_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let pending: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<MeshFilter>()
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

    let loader = MeshLoader;
    let mut loaded = 0;
    for (entity, asset_id) in pending {
        let Some(bytes) = resolve(asset_id) else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let mesh = match loader.load(&bytes, &mut ctx) {
            Ok(mesh) => mesh,
            Err(_) => continue,
        };
        if let Some(filter) = world.get_component::<MeshFilter>(entity) {
            filter.mesh.set_loading();
            if filter.mesh.set_loaded(mesh) {
                loaded += 1;
            }
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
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
}
