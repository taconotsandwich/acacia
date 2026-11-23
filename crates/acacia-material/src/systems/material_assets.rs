use std::collections::HashSet;

use acacia_core::{Asset, AssetId};
use acacia_ecs::IncludeInactive;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_loader::AssetServer;
use acacia_render3d::{BillboardRenderer, Decal, InstancedMeshRenderer, MaterialId, MeshRenderer};
use acacia_shader::Shader;

use crate::material::MaterialStore;
use crate::pbr::PbrMaterial;
use crate::project_material::{AuthoredMaterialAsset, AuthoredMaterialStore};
use crate::shader_graph::ShaderGraphMaterial;
use crate::stylized::StylizedMaterial;
use crate::unlit::UnlitMaterial;
use acacia_render::material::{MaterialInstance, MaterialShader};

/// Loads the material assets that renderers, inactive ones too, and static
/// batches reference into the material stores before draw collection.
///
/// Each material is handled once, however many renderers name it. Each store
/// is borrowed mutably only where its contents change, so a frame with nothing
/// new to store leaves both untouched.
#[expect(clippy::too_many_arguments, reason = "ECS system parameters")]
pub fn sync_referenced_material_assets(
    meshes: Query<'_, &MeshRenderer, IncludeInactive>,
    instanced: Query<'_, &InstancedMeshRenderer, IncludeInactive>,
    billboards: Query<'_, &BillboardRenderer, IncludeInactive>,
    decals: Query<'_, &Decal, IncludeInactive>,
    server: Option<Res<'_, AssetServer>>,
    static_batches: Option<Res<'_, acacia_render3d::StaticInstanceBatches>>,
    material_store: Option<ResMut<'_, MaterialStore>>,
    mut authored_store: Option<ResMut<'_, AuthoredMaterialStore>>,
) {
    let (Some(server), Some(mut material_store)) = (server, material_store) else {
        return;
    };

    let mut handled = HashSet::new();
    let mut live_authored = HashSet::new();
    let static_materials = static_batches
        .iter()
        .flat_map(|batches| batches.batches().map(|batch| batch.material));
    let decal_materials = decals.iter().map(|(_, decal)| MaterialId(decal.material()));
    // Decals come last: a material refused for a decal counts as handled, and
    // any other renderer that names it still needs it loaded.
    for (material, on_decal) in meshes
        .iter()
        .map(|(_, renderer)| renderer.material())
        .chain(instanced.iter().map(|(_, renderer)| renderer.material()))
        .chain(billboards.iter().map(|(_, renderer)| renderer.material()))
        .chain(static_materials)
        .map(|material| (material, false))
        .chain(decal_materials.map(|material| (material, true)))
    {
        if material.0 == acacia_core::AssetId::NIL || !handled.insert(material) {
            continue;
        }

        let material_id = material.0;
        // A decal draws a plain surface where its material is none of the
        // built-in kinds, so nothing else is loaded for it, or reported as
        // missing.
        if on_decal && !is_builtin_material_asset(&server, material_id) {
            continue;
        }
        if is_authored_material_asset(&server, material_id) {
            live_authored.insert(material);
            if let Some(authored_store) = authored_store.as_mut()
                && let Some(asset) = loaded_authored_material(&server, material_id)
                && !authored_store
                    .get(material)
                    .is_some_and(|current| current.matches_sources(&asset))
            {
                authored_store.insert(material, asset);
            }
            continue;
        }
        if material_store.contains(material) {
            continue;
        }
        if is_shader_graph_material_asset(&server, material_id) {
            let handle = match server.get_handle::<ShaderGraphMaterial>(material_id) {
                Some(handle) => handle,
                _ => {
                    if server.has_catalog_entry(material_id) {
                        server.load::<ShaderGraphMaterial>(material_id)
                    } else {
                        continue;
                    }
                }
            };

            if let Some(material) = handle.get() {
                match resolve_graph_material(&server, &material) {
                    Ok(Some(material)) => {
                        material_store.insert(MaterialId(material_id), material);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        tracing::error!(%material_id, %error, "shader graph material was rejected");
                    }
                }
            }
        } else if is_stylized_material_asset(&server, material_id) {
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
            if !material_store.reported_unhydratable(material) && material_store.report_unhydratable(material) {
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
    if let Some(authored_store) = authored_store.as_mut()
        && authored_store.iter().any(|(id, _)| !live_authored.contains(&id))
    {
        authored_store.retain(|id| live_authored.contains(&id));
    }
}

/// Adds the authored instances the asset server holds, but no renderer uses
/// yet, to `AuthoredMaterialStore`, so scene warm-up prepares them too. The
/// next sync drops them again until a renderer uses them; the pipelines
/// warm-up built for them stay in the device's pipeline cache.
pub(crate) fn sync_loaded_authored_materials(
    server: Option<Res<'_, AssetServer>>,
    mut authored_store: Option<ResMut<'_, AuthoredMaterialStore>>,
    authored_overrides: Option<Res<'_, AuthoredMaterialOverrideStore>>,
) {
    let (Some(server), Some(authored_store)) = (server, authored_store.as_deref_mut()) else {
        return;
    };
    let instances = server.entry_ids_matching(|entry| entry.type_name == <MaterialInstance as Asset>::TYPE_NAME);
    for asset_id in instances {
        let material = MaterialId(asset_id);
        let loaded = server
            .get_handle::<MaterialInstance>(asset_id)
            .is_some_and(|handle| handle.get().is_some());
        if !loaded || authored_store.contains(material) {
            continue;
        }
        sync_authored_material(
            &server,
            material,
            asset_id,
            authored_store,
            authored_overrides
                .as_deref()
                .and_then(|overrides| overrides.get(material)),
        );
    }
}

fn resolve_graph_material(
    server: &AssetServer,
    material: &ShaderGraphMaterial,
) -> Result<Option<ShaderGraphMaterial>, String> {
    if material.is_ready() {
        return Ok(Some(material.clone()));
    }
    if material.pending.is_none() {
        return Err("shader graph material has neither reflected nor pending state".to_owned());
    }
    let reflection_id = material.reflection_id();
    let reflection = server
        .get_handle::<acacia_shader::ShaderGraphReflection>(reflection_id)
        .unwrap_or_else(|| server.load::<acacia_shader::ShaderGraphReflection>(reflection_id));
    let Some(reflection) = reflection.get() else {
        return Ok(None);
    };
    let textures = material
        .effective_texture_assets(reflection.as_ref())?
        .into_iter()
        .map(|(name, id)| (name, canonical_image_handle(server, id)))
        .collect();
    material.resolve(reflection, textures).map(Some)
}

fn canonical_image_handle(server: &AssetServer, id: AssetId) -> acacia_loader::Handle<acacia_image::Texture> {
    server
        .get_handle::<acacia_image::Texture>(id)
        .unwrap_or_else(|| server.load::<acacia_image::Texture>(id))
}

fn bind_unlit_material_dependencies(server: &AssetServer, material: &mut UnlitMaterial) {
    if let Some(handle) = material.albedo_texture.as_ref() {
        material.albedo_texture = Some(canonical_image_handle(server, handle.id()));
    }
}

fn bind_stylized_material_dependencies(server: &AssetServer, material: &mut StylizedMaterial) {
    if let Some(handle) = material.albedo_texture.as_ref() {
        material.albedo_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.normal_texture_asset.as_ref() {
        material.normal_texture_asset = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.shade_texture_asset.as_ref() {
        material.shade_texture_asset = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.shade_mask_texture_asset.as_ref() {
        material.shade_mask_texture_asset = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.matcap_texture_asset.as_ref() {
        material.matcap_texture_asset = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.matcap_mask_texture_asset.as_ref() {
        material.matcap_mask_texture_asset = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.rim_mask_texture_asset.as_ref() {
        material.rim_mask_texture_asset = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.outline_mask_texture_asset.as_ref() {
        material.outline_mask_texture_asset = Some(canonical_image_handle(server, handle.id()));
    }
}

fn bind_pbr_material_dependencies(server: &AssetServer, material: &mut PbrMaterial) {
    if let Some(handle) = material.albedo_texture.as_ref() {
        material.albedo_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.normal_texture.as_ref() {
        material.normal_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.metallic_roughness_texture.as_ref() {
        material.metallic_roughness_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.emissive_texture.as_ref() {
        material.emissive_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.clearcoat_texture.as_ref() {
        material.clearcoat_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.clearcoat_normal_texture.as_ref() {
        material.clearcoat_normal_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.sheen_color_texture.as_ref() {
        material.sheen_color_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.specular_texture.as_ref() {
        material.specular_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.transmission_texture.as_ref() {
        material.transmission_texture = Some(canonical_image_handle(server, handle.id()));
    }
    if let Some(handle) = material.anisotropy_texture.as_ref() {
        material.anisotropy_texture = Some(canonical_image_handle(server, handle.id()));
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

fn is_builtin_material_asset(server: &AssetServer, id: AssetId) -> bool {
    is_stylized_material_asset(server, id) || is_pbr_material_asset(server, id) || is_unlit_material_asset(server, id)
}

fn is_authored_material_asset(server: &AssetServer, id: AssetId) -> bool {
    server.type_name_for_id(id).as_deref() == Some(<MaterialInstance as Asset>::TYPE_NAME)
}

/// The project material `asset_id` with its shader and textures; `None`, and
/// the missing part requested, until the material and its shader are loaded.
fn loaded_authored_material(server: &AssetServer, asset_id: AssetId) -> Option<AuthoredMaterialAsset> {
    let instance_handle = server
        .get_handle::<MaterialInstance>(asset_id)
        .unwrap_or_else(|| server.load::<MaterialInstance>(asset_id));
    let instance = instance_handle.get()?;
    let shader_id = acacia_render::engine::material_instance_shader(&instance).id();
    let shader_handle = server
        .get_handle::<MaterialShader>(shader_id)
        .unwrap_or_else(|| server.load::<MaterialShader>(shader_id));
    let shader = shader_handle.get()?;
    let shader_asset_id = shader.shader.id();
    let shader_asset_handle = server
        .get_handle::<Shader>(shader_asset_id)
        .unwrap_or_else(|| server.load::<Shader>(shader_asset_id));
    let shader_asset = shader_asset_handle.get()?;
    let textures = acacia_render::engine::material_instance_textures(&instance)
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
    Some(AuthoredMaterialAsset::new(instance, shader, shader_asset, textures))
}

fn is_shader_graph_material_asset(server: &AssetServer, id: AssetId) -> bool {
    server.type_name_for_id(id).as_deref() == Some(<ShaderGraphMaterial as Asset>::TYPE_NAME)
}

#[cfg(test)]
#[path = "../tests/systems/material_assets/mod.rs"]
mod tests;
