use acacia_core::{Asset, AssetId};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::Active;
use acacia_loader::AssetServer;
use acacia_render3d::components::MeshRenderer3D;

use crate::material::MaterialStore;
use crate::pbr::PbrMaterial;
use crate::stylized::StylizedMaterial;
use crate::unlit::UnlitMaterial;

/// Loads referenced material assets into `MaterialStore` before draw collection.
pub fn sync_referenced_material_assets(
    renderers: Query<'_, &MeshRenderer3D, Active>,
    server: Option<Res<'_, AssetServer>>,
    mut material_store: Option<ResMut<'_, MaterialStore>>,
) {
    let (Some(server), Some(material_store)) = (server, material_store.as_deref_mut()) else {
        return;
    };

    for renderer in renderers.iter() {
        if renderer.material.0 == acacia_core::AssetId::NIL
            || material_store.contains(renderer.material)
        {
            continue;
        }

        let material_id = renderer.material.0;
        if is_stylized_material_asset(&server, material_id) {
            let handle = if let Some(handle) = server.get_handle::<StylizedMaterial>(material_id) {
                handle
            } else if server.has_catalog_entry(material_id) {
                server.load::<StylizedMaterial>(material_id)
            } else {
                continue;
            };

            if let Some(material) = handle.get() {
                let mut material = (*material).clone();
                bind_stylized_material_dependencies(&server, &mut material);
                material_store.insert(renderer.material, material);
            }
        } else if is_pbr_material_asset(&server, material_id) {
            let handle = if let Some(handle) = server.get_handle::<PbrMaterial>(material_id) {
                handle
            } else if server.has_catalog_entry(material_id) {
                server.load::<PbrMaterial>(material_id)
            } else {
                continue;
            };

            if let Some(material) = handle.get() {
                let mut material = (*material).clone();
                bind_pbr_material_dependencies(&server, &mut material);
                material_store.insert(renderer.material, material);
            }
        } else if is_unlit_material_asset(&server, material_id) {
            let handle = if let Some(handle) = server.get_handle::<UnlitMaterial>(material_id) {
                handle
            } else if server.has_catalog_entry(material_id) {
                server.load::<UnlitMaterial>(material_id)
            } else {
                continue;
            };

            if let Some(material) = handle.get() {
                let mut material = (*material).clone();
                bind_unlit_material_dependencies(&server, &mut material);
                material_store.insert(renderer.material, material);
            }
        } else {
            // No material loader claims this catalog type name, so the asset
            // can never reach the store and the draw list will skip the entity
            // on every frame from here on. Say which material and which name,
            // once, rather than leaving the renderer silently empty.
            if material_store.report_unhydratable(renderer.material) {
                match server.type_name_for_id(material_id) {
                    Some(type_name) => tracing::warn!(
                        "material {material_id} is catalogued as `{type_name}`, which no material \
                         loader claims; it will not be rendered"
                    ),
                    None => tracing::warn!(
                        "material {material_id} has no catalog entry; it will not be rendered"
                    ),
                }
            }
            continue;
        }
    }
}

fn canonical_image_handle(
    server: &AssetServer,
    handle: &acacia_loader::Handle<acacia_image::Texture>,
) -> acacia_loader::Handle<acacia_image::Texture> {
    let id = handle.id();
    server
        .get_handle::<acacia_image::Texture>(id)
        .unwrap_or_else(|| server.load::<acacia_image::Texture>(id))
}

fn bind_unlit_material_dependencies(server: &AssetServer, material: &mut UnlitMaterial) {
    if let Some(handle) = material.albedo_texture.as_ref() {
        material.albedo_texture = Some(canonical_image_handle(server, handle));
    }
}

fn bind_stylized_material_dependencies(server: &AssetServer, material: &mut StylizedMaterial) {
    if let Some(handle) = material.albedo_texture.as_ref() {
        material.albedo_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.normal_texture.as_ref() {
        material.normal_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.shade_texture.as_ref() {
        material.shade_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.shade_mask_texture.as_ref() {
        material.shade_mask_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.matcap_texture.as_ref() {
        material.matcap_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.matcap_mask_texture.as_ref() {
        material.matcap_mask_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.rim_mask_texture.as_ref() {
        material.rim_mask_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.outline_mask_texture.as_ref() {
        material.outline_mask_texture = Some(canonical_image_handle(server, handle));
    }
}

fn bind_pbr_material_dependencies(server: &AssetServer, material: &mut PbrMaterial) {
    if let Some(handle) = material.albedo_texture.as_ref() {
        material.albedo_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.normal_texture.as_ref() {
        material.normal_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.metallic_roughness_texture.as_ref() {
        material.metallic_roughness_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.occlusion_texture.as_ref() {
        material.occlusion_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.emissive_texture.as_ref() {
        material.emissive_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.alpha_texture.as_ref() {
        material.alpha_texture = Some(canonical_image_handle(server, handle));
    }
}

fn is_stylized_material_asset(server: &AssetServer, id: AssetId) -> bool {
    // Material variants are distinguished by their registered type name
    // (set by the importer from the `.acaciadata` `type = "..."` header).
    server.type_name_for_id(id).as_deref() == Some(<StylizedMaterial as Asset>::TYPE_NAME)
}

fn is_pbr_material_asset(server: &AssetServer, id: AssetId) -> bool {
    server.type_name_for_id(id).as_deref() == Some(<PbrMaterial as Asset>::TYPE_NAME)
}

fn is_unlit_material_asset(server: &AssetServer, id: AssetId) -> bool {
    server.type_name_for_id(id).as_deref() == Some(<UnlitMaterial as Asset>::TYPE_NAME)
}

#[cfg(test)]
#[path = "../tests/systems/material_assets/mod.rs"]
mod tests;
