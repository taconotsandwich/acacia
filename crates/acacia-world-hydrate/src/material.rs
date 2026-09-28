use std::collections::{HashMap, HashSet};

use acacia_core::{Asset, AssetId, Resource};
use acacia_ecs::{IncludeInactive, World};
use acacia_image::{ImageLoader, Texture};
use acacia_loader::{AssetLoader, Handle, LoadContext};
use acacia_material::material::MaterialTextureSources;
use acacia_material::{
    Material, MaterialLoader, MaterialStore, PbrMaterial, PbrMaterialLoader, StylizedMaterial,
    StylizedMaterialLoader,
};
use acacia_render3d::components::{MaterialId, MeshRenderer3D};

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
/// `resolve` returns the exact imported artifact for a material id. Materials
/// already present in the store are left untouched.
///
/// `resolve_texture` returns the exact imported artifact for a referenced
/// texture id. It hydrates each freshly inserted material's dependencies so the
/// renderer binds real textures instead of the white fallback.
pub fn hydrate_material_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
    resolve_texture: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let already_loaded = |world: &mut World, id: AssetId| {
        world
            .get_resource::<MaterialStore>()
            .is_some_and(|store| store.contains(MaterialId(id)))
    };

    let mut pending = Vec::new();
    world.for_each_instance::<MeshRenderer3D>(IncludeInactive, |entity, renderer| {
        let id = renderer.material.0;
        if id != AssetId::NIL {
            pending.push((entity, id));
        }
    });

    let mut loaded = 0;
    for (_entity, asset_id) in pending {
        if already_loaded(world, asset_id) {
            continue;
        }
        let Some(bytes) = resolve(asset_id) else {
            continue;
        };
        if let Some(dependencies) = insert_material_from_bytes(world, asset_id, &bytes) {
            loaded += 1;
            record_direct_hydrated_material(world, MaterialId(asset_id));
            hydrate_material_textures(world, asset_id, &dependencies, &resolve_texture);
        }
    }
    loaded
}

pub fn clear_direct_hydrated_material_assets(world: &mut World) -> usize {
    let Some(owned) = world.remove_resource::<DirectHydratedMaterialIds>() else {
        return 0;
    };
    let Some(store) = world.get_resource_mut::<MaterialStore>() else {
        return 0;
    };
    owned.ids.into_iter().filter(|id| store.remove(*id)).count()
}

fn record_direct_hydrated_material(world: &mut World, id: MaterialId) {
    if world.get_resource::<DirectHydratedMaterialIds>().is_none() {
        world.insert_resource(DirectHydratedMaterialIds::default());
    }
    if let Some(owned) = world.get_resource_mut::<DirectHydratedMaterialIds>() {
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
    resolve_texture: &impl Fn(AssetId) -> Option<Vec<u8>>,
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
        let image = decoded
            .entry(id)
            .or_insert_with(|| decode_texture(id, resolve_texture));
        let Some(image) = image.as_ref() else {
            continue;
        };
        let updated = handle.set_loading() && handle.set_loaded(image.clone());
        if updated {
            loaded += 1;
        }
    }
    loaded
}

fn decode_texture(
    id: AssetId,
    resolve_texture: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> Option<Texture> {
    let bytes = resolve_texture(id)?;
    let mut ctx = LoadContext::new(id);
    ctx.extension = Some("acaciadata".to_string());
    match ImageLoader.load(&bytes, &mut ctx) {
        Ok(image) => Some(image),
        Err(err) => {
            tracing::debug!(texture = %id, %err, "editor viewport: texture decode failed");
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
            textures.occlusion.asset,
            textures.emissive.asset,
            textures.alpha.asset,
            textures.clearcoat.asset,
            textures.clearcoat_roughness.asset,
            textures.clearcoat_normal.asset,
            textures.sheen_color.asset,
            textures.sheen_roughness.asset,
            textures.specular.asset,
            textures.transmission.asset,
            textures.thickness.asset,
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
/// every referenced texture), or `None` when no material was inserted.
///
/// The returned dependencies are hydrated by [`hydrate_material_textures`] so
/// the material's texture handles carry real images. Untextured materials (the
/// scaffold default) return an empty dependency list and render unchanged.
fn insert_material_from_bytes(
    world: &mut World,
    asset_id: AssetId,
    bytes: &[u8],
) -> Option<Vec<AssetId>> {
    let store = world.get_resource_mut::<MaterialStore>()?;
    let material_id = MaterialId(asset_id);
    let mut ctx = LoadContext::new(asset_id);
    let inserted = match material_type_header(bytes).as_deref() {
        Some(type_name) if type_name == PbrMaterial::TYPE_NAME => {
            match PbrMaterialLoader.load(bytes, &mut ctx) {
                Ok(material) => {
                    store.insert(material_id, material);
                    true
                }
                Err(_) => false,
            }
        }
        Some(type_name) if type_name == StylizedMaterial::TYPE_NAME => {
            match StylizedMaterialLoader.load(bytes, &mut ctx) {
                Ok(material) => {
                    store.insert(material_id, material);
                    true
                }
                Err(_) => false,
            }
        }
        // Unlit is the default route, covering the `acacia.material.unlit`
        // header and any material without an explicit type.
        _ => match MaterialLoader.load(bytes, &mut ctx) {
            Ok(material) => {
                store.insert(material_id, material);
                true
            }
            Err(_) => false,
        },
    };
    inserted.then_some(ctx.dependencies)
}

/// Read the `type` envelope key from a compiled material artifact.
fn material_type_header(bytes: &[u8]) -> Option<String> {
    let value = acacia_binary::binary_value::decode(bytes).ok()?;
    value
        .get("type")
        .and_then(|value| value.as_str())
        .map(str::to_string)
}

#[cfg(test)]
#[path = "tests/material/mod.rs"]
mod tests;
