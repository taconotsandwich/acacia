use std::collections::HashSet;

use acacia_core::{Asset, AssetId};
use acacia_ecs::IncludeInactive;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_loader::AssetServer;
use acacia_render3d::MaterialId;
use acacia_render3d::components::MeshRenderer;
use acacia_shader::Shader;

use crate::material::MaterialStore;
use crate::pbr::PbrMaterial;
use crate::project_material::{
    AuthoredMaterialAsset, AuthoredMaterialOverrideSet, AuthoredMaterialOverrideStore, AuthoredMaterialStore,
};
use crate::stylized::StylizedMaterial;
use crate::unlit::UnlitMaterial;
use acacia_render::material::{MaterialInstance, MaterialShader};

/// Loads referenced material assets into `MaterialStore` before draw collection.
pub fn sync_referenced_material_assets(
    renderers: Query<'_, &MeshRenderer, IncludeInactive>,
    server: Option<Res<'_, AssetServer>>,
    static_batches: Option<Res<'_, acacia_render3d::StaticInstanceBatches>>,
    mut material_store: Option<ResMut<'_, MaterialStore>>,
    mut authored_store: Option<ResMut<'_, AuthoredMaterialStore>>,
    authored_overrides: Option<Res<'_, AuthoredMaterialOverrideStore>>,
) {
    let (Some(server), Some(material_store)) = (server, material_store.as_deref_mut()) else {
        return;
    };

    let mut live_authored = HashSet::new();
    let static_materials = static_batches
        .iter()
        .flat_map(|batches| batches.batches().map(|batch| batch.material));
    for material in renderers
        .iter()
        .map(|(_, renderer)| renderer.material())
        .chain(static_materials)
    {
        if material.0 == acacia_core::AssetId::NIL {
            continue;
        }

        let material_id = material.0;
        if is_authored_material_asset(&server, material_id) {
            live_authored.insert(material);
            if let Some(authored_store) = authored_store.as_deref_mut() {
                sync_authored_material(
                    &server,
                    material,
                    material_id,
                    authored_store,
                    authored_overrides
                        .as_deref()
                        .and_then(|overrides| overrides.get(material)),
                );
            }
            continue;
        }
        if material_store.contains(material) {
            continue;
        }
        if is_stylized_material_asset(&server, material_id) {
            let handle = match server.get_handle::<StylizedMaterial>(material_id) {
                Some(handle) => handle,
                _ => {
                    if server.has_catalog_entry(material_id) {
                        server.load::<StylizedMaterial>(material_id)
                    } else {
                        continue;
                    }
                }
            };

            if let Some(material) = handle.get() {
                let mut material = (*material).clone();
                bind_stylized_material_dependencies(&server, &mut material);
                material_store.insert(MaterialId(material_id), material);
            }
        } else if is_pbr_material_asset(&server, material_id) {
            let handle = match server.get_handle::<PbrMaterial>(material_id) {
                Some(handle) => handle,
                _ => {
                    if server.has_catalog_entry(material_id) {
                        server.load::<PbrMaterial>(material_id)
                    } else {
                        continue;
                    }
                }
            };

            if let Some(material) = handle.get() {
                let mut material = (*material).clone();
                bind_pbr_material_dependencies(&server, &mut material);
                material_store.insert(MaterialId(material_id), material);
            }
        } else if is_unlit_material_asset(&server, material_id) {
            let handle = match server.get_handle::<UnlitMaterial>(material_id) {
                Some(handle) => handle,
                _ => {
                    if server.has_catalog_entry(material_id) {
                        server.load::<UnlitMaterial>(material_id)
                    } else {
                        continue;
                    }
                }
            };

            if let Some(material) = handle.get() {
                let mut material = (*material).clone();
                bind_unlit_material_dependencies(&server, &mut material);
                material_store.insert(MaterialId(material_id), material);
            }
        } else {
            // No material loader claims this catalog type name, so the asset
            // can never reach the store and the draw list will skip the entity
            // on every frame from here on. Say which material and which name,
            // once, rather than leaving the renderer silently empty.
            if material_store.report_unhydratable(material) {
                match server.type_name_for_id(material_id) {
                    Some(type_name) => tracing::warn!(
                        "material {material_id} is catalogued as `{type_name}`, which no material \
                         loader claims; it will not be rendered"
                    ),
                    None => tracing::warn!("material {material_id} has no catalog entry; it will not be rendered"),
                }
            }
            continue;
        }
    }
    if let Some(authored_store) = authored_store.as_deref_mut() {
        authored_store.retain(|id| live_authored.contains(&id));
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
    if let Some(handle) = material.normal_texture_asset.as_ref() {
        material.normal_texture_asset = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.shade_texture_asset.as_ref() {
        material.shade_texture_asset = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.shade_mask_texture_asset.as_ref() {
        material.shade_mask_texture_asset = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.matcap_texture_asset.as_ref() {
        material.matcap_texture_asset = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.matcap_mask_texture_asset.as_ref() {
        material.matcap_mask_texture_asset = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.rim_mask_texture_asset.as_ref() {
        material.rim_mask_texture_asset = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.outline_mask_texture_asset.as_ref() {
        material.outline_mask_texture_asset = Some(canonical_image_handle(server, handle));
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
    if let Some(handle) = material.emissive_texture.as_ref() {
        material.emissive_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.clearcoat_texture.as_ref() {
        material.clearcoat_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.clearcoat_normal_texture.as_ref() {
        material.clearcoat_normal_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.sheen_color_texture.as_ref() {
        material.sheen_color_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.specular_texture.as_ref() {
        material.specular_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.transmission_texture.as_ref() {
        material.transmission_texture = Some(canonical_image_handle(server, handle));
    }
    if let Some(handle) = material.anisotropy_texture.as_ref() {
        material.anisotropy_texture = Some(canonical_image_handle(server, handle));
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

fn is_authored_material_asset(server: &AssetServer, id: AssetId) -> bool {
    server.type_name_for_id(id).as_deref() == Some(<MaterialInstance as Asset>::TYPE_NAME)
}

fn sync_authored_material(
    server: &AssetServer,
    material_id: MaterialId,
    asset_id: AssetId,
    store: &mut AuthoredMaterialStore,
    overrides: Option<&AuthoredMaterialOverrideSet>,
) {
    let instance_handle = server
        .get_handle::<MaterialInstance>(asset_id)
        .unwrap_or_else(|| server.load::<MaterialInstance>(asset_id));
    let Some(instance) = instance_handle.get() else {
        return;
    };
    let shader_id = instance.shader.id();
    let shader_handle = server
        .get_handle::<MaterialShader>(shader_id)
        .unwrap_or_else(|| server.load::<MaterialShader>(shader_id));
    let Some(shader) = shader_handle.get() else {
        return;
    };
    let shader_asset_id = shader.shader.id();
    let shader_asset_handle = server
        .get_handle::<Shader>(shader_asset_id)
        .unwrap_or_else(|| server.load::<Shader>(shader_asset_id));
    let Some(shader_asset) = shader_asset_handle.get() else {
        return;
    };
    let textures = instance
        .textures
        .iter()
        .map(|texture| {
            (!texture.texture.is_nil()).then(|| {
                let id = texture.texture.id();
                server
                    .get_handle::<acacia_image::Texture>(id)
                    .unwrap_or_else(|| server.load::<acacia_image::Texture>(id))
            })
        })
        .collect();
    let source_changed = store.insert(
        material_id,
        AuthoredMaterialAsset::new(instance, shader, shader_asset, textures),
    );
    let Some(asset) = store.get_mut(material_id) else {
        return;
    };
    let overrides_changed = match asset.apply_overrides(overrides) {
        Ok(changed) => changed,
        Err(error) => {
            tracing::warn!("authored material {asset_id} ignored runtime overrides: {error}");
            true
        }
    };
    if source_changed || overrides_changed {
        asset.textures = asset
            .texture_refs
            .iter()
            .map(|texture| {
                (!texture.is_nil()).then(|| {
                    let id = texture.id();
                    server
                        .get_handle::<acacia_image::Texture>(id)
                        .unwrap_or_else(|| server.load::<acacia_image::Texture>(id))
                })
            })
            .collect();
    }
}

#[cfg(test)]
#[path = "../tests/systems/material_assets/mod.rs"]
mod tests;
