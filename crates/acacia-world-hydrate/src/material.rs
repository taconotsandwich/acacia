use std::collections::{HashMap, HashSet};

use acacia_core::{Asset, AssetId, Resource};
use acacia_ecs::{IncludeInactive, World};
use acacia_image::{ImageLoader, Texture};
use acacia_loader::{ArtifactReader, AssetError, AssetLoader, Handle, LoadContext};
use acacia_material::material::MaterialTextureSources;
use acacia_material::{
    Material, MaterialLoader, MaterialStore, PbrMaterial, PbrMaterialLoader, StylizedMaterial, StylizedMaterialLoader,
    UnlitMaterial,
};
use acacia_render::material::MaterialInstance;
use acacia_render3d::{BillboardRenderer, Decal, InstancedMeshRenderer, MaterialId, MeshRenderer};

#[derive(Default)]
struct DirectHydratedMaterialIds {
    ids: HashSet<MaterialId>,
}

impl Resource for DirectHydratedMaterialIds {}

/// The viewport's material equivalent of `hydrate_mesh_assets`.
///
/// `sync_referenced_material_assets` only resolves materials through the
/// `AssetServer` catalog, which exists exclusively in built runtime data. A
/// fresh project has no catalog, so its materials never reach the viewport's
/// `MaterialStore` and every referenced material is skipped each frame. This
/// loads compiled material artifacts directly into the store, routing by the
/// `type = "..."` header so draw-list collection picks the right pass.
///
/// It loads what mesh and billboard renderers and decals name, inactive ones
/// too. A default decal names a random id, which `materials` reads nothing
/// for, and draws a plain surface.
///
/// `materials` reads the exact imported artifact for a material id. Materials
/// already present in the store are left untouched.
///
/// `textures` reads the exact imported artifact for a referenced texture id.
/// It hydrates each freshly inserted material's dependencies so the renderer
/// binds real textures instead of the white fallback.
///
/// A material or texture that does not decode is handed back to the reader
/// that read it, and is left out.
pub fn hydrate_material_assets(
    world: &mut World,
    materials: &dyn ArtifactReader,
    textures: &dyn ArtifactReader,
) -> usize {
    let already_loaded = |world: &mut World, id: AssetId| {
        world
            .get_resource::<MaterialStore>()
            .is_some_and(|store| store.contains(MaterialId(id)))
    };

    let mut pending = Vec::new();
    world.for_each_instance::<MeshRenderer>(IncludeInactive, |_, renderer| pending.push(renderer.material().id()));
    world.for_each_instance::<InstancedMeshRenderer>(IncludeInactive, |_, renderer| {
        pending.push(renderer.material().id())
    });
    world.for_each_instance::<BillboardRenderer>(IncludeInactive, |_, renderer| pending.push(renderer.material().id()));
    world.for_each_instance::<Decal>(IncludeInactive, |_, decal| pending.push(decal.material().id()));

    let mut loaded = 0;
    for asset_id in pending {
        if asset_id == AssetId::NIL || already_loaded(world, asset_id) {
            continue;
        }
        let Some(bytes) = materials.read(asset_id) else {
            continue;
        };
        match insert_material_from_bytes(world, asset_id, &bytes) {
            Ok(Some(dependencies)) => {
                loaded += 1;
                record_direct_hydrated_material(world, MaterialId(asset_id));
                hydrate_material_textures(world, asset_id, &dependencies, textures);
            }
            Ok(None) => {}
            Err(error) => materials.undecodable(asset_id, error.to_string()),
        }
    }
    loaded
}

pub fn clear_direct_hydrated_material_assets(world: &mut World) -> usize {
    let Some(owned) = world.remove_resource::<DirectHydratedMaterialIds>() else {
        return 0;
    };
    let Some(mut store) = world.get_resource_mut::<MaterialStore>() else {
        return 0;
    };
    owned.ids.into_iter().filter(|id| store.remove(*id)).count()
}

fn record_direct_hydrated_material(world: &mut World, id: MaterialId) {
    if world.get_resource::<DirectHydratedMaterialIds>().is_none() {
        world.insert_resource(DirectHydratedMaterialIds::default());
    }
    if let Some(mut owned) = world.get_resource_mut::<DirectHydratedMaterialIds>() {
        owned.ids.insert(id);
    }
}

/// Decode each of `dependencies` once and load the resulting [`Texture`] onto the
/// matching texture handles stored inside the material `material_id` holds in
/// the `MaterialStore`.
///
/// Each material loader constructs its own `Arc`-backed `Handle` per slot, so
/// the same texture id can appear behind several distinct handles. `set_loaded`
/// must be called on the very handle instance the material stores - calling it
/// on a fresh `Handle::new(id)` would not affect the rendered material - so this
/// walks every texture accessor slot and loads each `Some(handle)` whose id
/// matches and which is not already loaded. Bytes are decoded at most once per
/// id (cached) and cloned per handle. Missing or undecodable textures leave the
/// handle unloaded; the bind-group builder keeps the white fallback for those.
fn hydrate_material_textures(
    world: &mut World,
    material_id: AssetId,
    dependencies: &[AssetId],
    textures: &dyn ArtifactReader,
) -> usize {
    if dependencies.is_empty() {
        return 0;
    }
    let Some(store) = world.get_resource::<MaterialStore>() else {
        return 0;
    };
    let Some(material) = store.material(MaterialId(material_id)) else {
        return 0;
    };

    let mut loaded = 0;
    let mut decoded: HashMap<AssetId, Option<Texture>> = HashMap::new();
    for handle in material_texture_handles(material).into_iter().flatten() {
        let id = handle.id();
        if id == AssetId::NIL {
            continue;
        }
        if !dependencies.contains(&id) || handle.get().is_some() {
            continue;
        }
        let image = decoded.entry(id).or_insert_with(|| decode_texture(id, textures));
        let Some(image) = image.as_ref() else {
            continue;
        };
        let updated = acacia_loader::engine::handle_set_loading(handle)
            && acacia_loader::engine::handle_set_loaded(handle, image.clone());
        if updated {
            loaded += 1;
        }
    }
    loaded
}

fn decode_texture(id: AssetId, textures: &dyn ArtifactReader) -> Option<Texture> {
    let bytes = textures.read(id)?;
    let mut ctx = LoadContext::new(id);
    ctx.extension = Some("acaciadata".to_string());
    match ImageLoader.load(&bytes, &mut ctx) {
        Ok(image) => Some(image),
        Err(err) => {
            tracing::debug!(texture = %id, %err, "editor viewport: texture decode failed");
            textures.undecodable(id, err.to_string());
            None
        }
    }
}

/// The optional texture handles a material can carry, in shader-slot order.
fn material_texture_handles(material: &dyn Material) -> Vec<Option<&Handle<Texture>>> {
    match material.texture_sources() {
        MaterialTextureSources::Unlit(textures) => vec![textures.base.asset],
        MaterialTextureSources::Lit(textures) => vec![textures.base.asset],
        MaterialTextureSources::Pbr(textures) => vec![
            textures.base.asset,
            textures.normal.asset,
            textures.metallic_roughness.asset,
            textures.emissive.asset,
            textures.clearcoat.asset,
            textures.clearcoat_normal.asset,
            textures.sheen_color.asset,
            textures.specular.asset,
            textures.transmission.asset,
            textures.anisotropy.asset,
        ],
        MaterialTextureSources::Stylized(textures) => vec![
            textures.base.asset,
            textures.normal.asset,
            textures.shade.asset,
            textures.shade_mask.asset,
            textures.matcap.asset,
            textures.matcap_mask.asset,
            textures.rim_mask.asset,
            textures.outline_mask.asset,
        ],
    }
}

/// Parse the `type = "..."` header from compiled material bytes, load the matching
/// material variant, and insert it into the world's `MaterialStore` under
/// `asset_id`. Returns the texture dependencies the loader recorded (the ids of
/// every referenced texture), an error when the bytes do not decode or carry an
/// unsupported type, or `Ok(None)` when the world has no `MaterialStore` or the
/// asset is an authored `MaterialInstance` (which loads through `AssetServer`
/// into `AuthoredMaterialStore`).
///
/// The returned dependencies are hydrated by [`hydrate_material_textures`] so
/// the material's texture handles carry real images. Untextured materials (the
/// scaffold default) return an empty dependency list and render unchanged.
fn insert_material_from_bytes(
    world: &mut World,
    asset_id: AssetId,
    bytes: &[u8],
) -> Result<Option<Vec<AssetId>>, AssetError> {
    let Some(mut store) = world.get_resource_mut::<MaterialStore>() else {
        return Ok(None);
    };
    let header = material_type_header(bytes)?;
    let material_id = MaterialId(asset_id);
    let mut ctx = LoadContext::new(asset_id);
    let inserted = match header {
        MaterialTypeHeader::Named(type_name) if type_name == PbrMaterial::TYPE_NAME => PbrMaterialLoader
            .load(bytes, &mut ctx)
            .map(|material| store.insert(material_id, material)),
        MaterialTypeHeader::Named(type_name) if type_name == StylizedMaterial::TYPE_NAME => StylizedMaterialLoader
            .load(bytes, &mut ctx)
            .map(|material| store.insert(material_id, material)),
        MaterialTypeHeader::Named(type_name) if type_name == UnlitMaterial::TYPE_NAME => MaterialLoader
            .load(bytes, &mut ctx)
            .map(|material| store.insert(material_id, material)),
        // Untyped scaffold materials default to unlit.
        MaterialTypeHeader::Untyped => MaterialLoader
            .load(bytes, &mut ctx)
            .map(|material| store.insert(material_id, material)),
        // Project-authored material instances take the AssetServer -> AuthoredMaterialStore path.
        MaterialTypeHeader::Named(type_name) if type_name == MaterialInstance::TYPE_NAME => return Ok(None),
        MaterialTypeHeader::Named(type_name) => Err(AssetError::Deserialize(format!(
            "unsupported material type `{type_name}`"
        ))),
    };
    inserted.map(|()| Some(ctx.dependencies))
}

enum MaterialTypeHeader {
    Named(String),
    Untyped,
}

/// Read the `type` envelope key from a compiled material artifact.
fn material_type_header(bytes: &[u8]) -> Result<MaterialTypeHeader, AssetError> {
    let value =
        acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
    match value.get("type") {
        None => Ok(MaterialTypeHeader::Untyped),
        Some(value) => value
            .as_str()
            .map(|name| MaterialTypeHeader::Named(name.to_string()))
            .ok_or_else(|| AssetError::Deserialize("material `type` header must be a string".to_string())),
    }
}

#[cfg(test)]
#[path = "tests/material/mod.rs"]
mod tests;
