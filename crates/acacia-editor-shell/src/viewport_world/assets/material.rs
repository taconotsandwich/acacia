use std::collections::{HashMap, HashSet};

use acacia_core::{AssetId, Entity, Resource};
use acacia_ecs::World;
use acacia_image::{Image, ImageLoader};
use acacia_loader::{AssetLoader, Handle, LoadContext};
use acacia_material::material::PBR_TEXTURE_SLOT_COUNT;
use acacia_material::{
    Material, MaterialLoader, MaterialStore, PbrMaterialLoader, StylizedMaterialLoader,
};
use acacia_render::components::{MaterialId, MeshRenderer};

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
/// loads `.acaciadata` material bytes directly into the store, routing by the
/// `type = "..."` header so draw-list collection picks the right pass - the
/// same way meshes hydrate straight from the import cache.
///
/// `resolve` returns the raw `.acaciadata` bytes for a material id (the shell
/// tries the import cache, then the project's `assets.registry` source path).
/// Materials already present in the store are left untouched.
///
/// `resolve_texture` returns the raw texture bytes for a referenced texture id
/// (the shell tries the `.tex` import cache, then `.bin`, then the source image
/// named by `assets.registry`). It is used to hydrate each freshly inserted
/// material's texture dependencies so the renderer binds real textures instead
/// of the white fallback.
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

    let pending: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<MeshRenderer>()
        .iter()
        .filter_map(|(entity, renderer)| {
            let id = renderer.material.0;
            if id == AssetId::NIL {
                None
            } else {
                Some((*entity, id))
            }
        })
        .collect();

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

/// Decode each of `dependencies` once and load the resulting [`Image`] onto the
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
    let mut decoded: HashMap<AssetId, Option<Image>> = HashMap::new();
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
) -> Option<Image> {
    let bytes = resolve_texture(id)?;
    let mut ctx = LoadContext::new(id);
    match ImageLoader.load(&bytes, &mut ctx) {
        Ok(image) => Some(image),
        Err(err) => {
            tracing::debug!(texture = %id, %err, "editor viewport: texture decode failed");
            None
        }
    }
}

/// The optional texture handles a material can carry, in shader-slot order.
fn material_texture_handles(
    material: &dyn Material,
) -> [Option<&Handle<Image>>; PBR_TEXTURE_SLOT_COUNT] {
    [
        material.base_texture(),
        material.normal_texture(),
        material.metallic_roughness_texture(),
        material.occlusion_texture(),
        material.emissive_texture(),
        material.alpha_texture(),
        material.clearcoat_texture(),
        material.clearcoat_roughness_texture(),
        material.clearcoat_normal_texture(),
        material.sheen_color_texture(),
        material.sheen_roughness_texture(),
        material.specular_texture(),
        material.transmission_texture(),
        material.thickness_texture(),
        material.anisotropy_texture(),
    ]
}

/// Parse the `type = "..."` header from `.acaciadata` bytes, load the matching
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
        Some("acacia.material.pbr") => match PbrMaterialLoader.load(bytes, &mut ctx) {
            Ok(material) => {
                store.insert(material_id, material);
                true
            }
            Err(_) => false,
        },
        Some("acacia.material.stylized") => match StylizedMaterialLoader.load(bytes, &mut ctx) {
            Ok(material) => {
                store.insert(material_id, material);
                true
            }
            Err(_) => false,
        },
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

/// Read the `type` envelope key from `.acaciadata` material bytes. Returns
/// `None` when the bytes are not UTF-8, not valid TOML, or carry no `type`.
fn material_type_header(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let table: acacia_binary::Table = toml::from_str(text).ok()?;
    table
        .get("type")
        .and_then(|value| value.as_str())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_image::ImageFormat;
    use acacia_material::PbrMaterial;

    fn world_with_material_renderer(material_id: AssetId) -> World {
        let mut world = World::new();
        world.register_component::<MeshRenderer>("MeshRenderer3D");
        world.insert_resource(MaterialStore::new());
        let entity = world.spawn();
        world.add_component(
            entity,
            MeshRenderer {
                material: MaterialId(material_id),
                ..Default::default()
            },
        );
        world
    }

    fn pbr_material_with_albedo(texture_id: AssetId) -> Vec<u8> {
        format!(
            "type = \"acacia.material.pbr\"\n\n\
             base_color = [1.0, 1.0, 1.0, 1.0]\n\
             albedo_texture = \"{texture_id}\"\n"
        )
        .into_bytes()
    }

    fn pbr_material_with_anisotropy(texture_id: AssetId) -> Vec<u8> {
        format!(
            "type = \"acacia.material.pbr\"\n\n\
             base_color = [1.0, 1.0, 1.0, 1.0]\n\
             anisotropy_texture = \"{texture_id}\"\n"
        )
        .into_bytes()
    }

    fn atex_1x1(pixel: [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"ATEX");
        bytes.extend_from_slice(&acacia_image::ATEX_V1.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&ImageFormat::Rgba8.stable_id().to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&pixel);
        bytes
    }

    fn png_1x1(pixel: [u8; 4]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba(pixel));
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    fn base_texture_loaded(world: &World, material_id: AssetId) -> bool {
        let store = world.get_resource::<MaterialStore>().unwrap();
        let material = store.material(MaterialId(material_id)).unwrap();
        material
            .base_texture()
            .map(|handle| handle.get().is_some())
            .unwrap_or(false)
    }

    #[test]
    fn hydrates_albedo_texture_from_the_tex_cache() {
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let tex_bytes = atex_1x1([10, 20, 30, 255]);
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |id| (id == texture_id).then(|| tex_bytes.clone()),
        );

        assert_eq!(loaded, 1, "the material should hydrate");
        assert!(
            base_texture_loaded(&world, material_id),
            "the albedo handle should carry the decoded ATEX image"
        );
        let store = world.get_resource::<MaterialStore>().unwrap();
        let image = store
            .material(MaterialId(material_id))
            .unwrap()
            .base_texture()
            .unwrap()
            .get()
            .unwrap();
        assert_eq!((image.width, image.height), (1, 1));
        assert_eq!(image.data, vec![10, 20, 30, 255]);
    }

    #[test]
    fn hydrates_albedo_texture_from_a_raw_png_source() {
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let png_bytes = png_1x1([200, 100, 50, 255]);
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |id| (id == texture_id).then(|| png_bytes.clone()),
        );

        assert_eq!(loaded, 1);
        assert!(
            base_texture_loaded(&world, material_id),
            "the albedo handle should carry the decoded PNG image"
        );
        let store = world.get_resource::<MaterialStore>().unwrap();
        let image = store
            .material(MaterialId(material_id))
            .unwrap()
            .base_texture()
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(image.data, vec![200, 100, 50, 255]);
    }

    #[test]
    fn hydrates_an_extension_texture_handle() {
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_anisotropy(texture_id);
        let tex_bytes = atex_1x1([10, 20, 30, 255]);
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |id| (id == texture_id).then(|| tex_bytes.clone()),
        );

        assert_eq!(loaded, 1);
        let store = world.get_resource::<MaterialStore>().unwrap();
        let image = store
            .material(MaterialId(material_id))
            .unwrap()
            .anisotropy_texture()
            .unwrap()
            .get()
            .expect("the extension texture handle should be hydrated");
        assert_eq!(image.data, vec![10, 20, 30, 255]);
    }

    #[test]
    fn direct_hydration_cleanup_preserves_programmatic_materials() {
        let imported_id = AssetId::new();
        let retained_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let texture_bytes = atex_1x1([10, 20, 30, 255]);
        let mut world = world_with_material_renderer(imported_id);
        world
            .get_resource_mut::<MaterialStore>()
            .unwrap()
            .insert(MaterialId(retained_id), PbrMaterial::default());

        assert_eq!(
            hydrate_material_assets(
                &mut world,
                |id| (id == imported_id).then(|| material_bytes.clone()),
                |id| (id == texture_id).then(|| texture_bytes.clone()),
            ),
            1
        );
        assert_eq!(clear_direct_hydrated_material_assets(&mut world), 1);

        let store = world.get_resource::<MaterialStore>().unwrap();
        assert!(!store.contains(MaterialId(imported_id)));
        assert!(store.contains(MaterialId(retained_id)));
        assert_eq!(clear_direct_hydrated_material_assets(&mut world), 0);
    }

    #[test]
    fn texture_hydration_is_idempotent() {
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let tex_bytes = atex_1x1([1, 2, 3, 255]);
        let mut world = world_with_material_renderer(material_id);

        let first = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |id| (id == texture_id).then(|| tex_bytes.clone()),
        );
        assert_eq!(first, 1);
        assert!(base_texture_loaded(&world, material_id));

        let second = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |_| panic!("texture resolver must not run once the material is loaded"),
        );
        assert_eq!(second, 0, "an already-loaded material is skipped");
        assert!(
            base_texture_loaded(&world, material_id),
            "the texture stays loaded across passes"
        );
    }

    #[test]
    fn missing_texture_leaves_the_handle_unloaded() {
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |_| None,
        );

        assert_eq!(loaded, 1, "the material still hydrates");
        assert!(
            !base_texture_loaded(&world, material_id),
            "an unresolved texture leaves its handle unloaded"
        );
    }

    #[test]
    fn untextured_material_hydrates_without_textures() {
        let material_id = AssetId::new();
        let material_bytes =
            b"type = \"acacia.material.unlit\"\n\nbase_color = [1.0, 1.0, 1.0, 1.0]\n".to_vec();
        let mut world = world_with_material_renderer(material_id);

        let loaded = hydrate_material_assets(
            &mut world,
            |id| (id == material_id).then(|| material_bytes.clone()),
            |_| panic!("an untextured material must not resolve any texture"),
        );

        assert_eq!(loaded, 1);
        let store = world.get_resource::<MaterialStore>().unwrap();
        assert!(store.contains(MaterialId(material_id)));
    }
}
