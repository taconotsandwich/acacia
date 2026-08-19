use acacia_core::AssetId;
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
            continue;
        }
    }
}

fn canonical_image_handle(
    server: &AssetServer,
    handle: &acacia_loader::Handle<acacia_image::Image>,
) -> acacia_loader::Handle<acacia_image::Image> {
    let id = handle.id();
    server
        .get_handle::<acacia_image::Image>(id)
        .unwrap_or_else(|| server.load::<acacia_image::Image>(id))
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
    server.type_name_for_id(id).as_deref() == Some("acacia.material.stylized")
}

fn is_pbr_material_asset(server: &AssetServer, id: AssetId) -> bool {
    server.type_name_for_id(id).as_deref() == Some("acacia.material.pbr")
}

fn is_unlit_material_asset(server: &AssetServer, id: AssetId) -> bool {
    server.type_name_for_id(id).as_deref() == Some("acacia.material.unlit")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::{MaterialLoader, PbrMaterialLoader, StylizedMaterialLoader};
    use acacia_ecs::{IntoSystem, System, World};
    use acacia_loader::{
        Catalog, CatalogEntry, Compression, GroupDescriptor, GroupId, MemoryProvider,
    };
    use acacia_model_import::MaterialPipeline;
    use acacia_render3d::MaterialId;

    /// A catalog holding the single material sub-asset under test.
    struct SingleEntryCatalog {
        entries: Vec<CatalogEntry>,
        group: GroupDescriptor,
    }

    impl Catalog for SingleEntryCatalog {
        fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
            self.entries.iter().find(|entry| entry.asset_id == id)
        }

        fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
            self.entries
                .iter()
                .find(|entry| entry.keys.iter().any(|entry_key| entry_key == key))
        }

        fn resolve_label(&self, _label: &str) -> Vec<&CatalogEntry> {
            Vec::new()
        }

        fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
            (self.group.id == id).then_some(&self.group)
        }

        fn all_entries(&self) -> &[CatalogEntry] {
            &self.entries
        }
    }

    /// Drives the real hydration system over a material sub-asset published
    /// exactly as the model importer publishes one: the catalog type name is
    /// the string the importer stamps for `pipeline`, and the compiled artifact
    /// is the baked envelope carrying that same string as its `type` header.
    ///
    /// Returns whether `MaterialStore` ever received the material.
    fn imported_material_reaches_store(pipeline: MaterialPipeline) -> bool {
        let material_id = AssetId::new();
        let type_name = pipeline.type_name();
        let body = acacia_binary::binary_value::encode(
            &toml::from_str::<acacia_binary::Value>(&format!(
                "type = \"{type_name}\"\n\nbase_color = [1.0, 1.0, 1.0, 1.0]\nalpha_mode = \"opaque\"\n"
            ))
            .expect("material envelope parses"),
        );
        let catalog = SingleEntryCatalog {
            entries: vec![CatalogEntry {
                asset_id: material_id,
                type_name: type_name.to_string(),
                content_group: GroupId(1),
                offset: 0,
                compressed_size: body.len() as u32,
                uncompressed_size: body.len() as u32,
                dependencies: Vec::new(),
                keys: vec!["project://assets/hero.fbx#material/0.acaciadata".to_string()],
                labels: Vec::new(),
            }],
            group: GroupDescriptor {
                id: GroupId(1),
                file: "materials.bin".to_string(),
                compression: Compression::None,
                always_loaded: true,
            },
        };

        let mut provider = MemoryProvider::new();
        provider.insert(material_id, body);
        let mut server = AssetServer::new();
        server.register_loader(MaterialLoader);
        server.register_loader(PbrMaterialLoader);
        server.register_loader(StylizedMaterialLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let mut world = World::new();
        world.register_component::<MeshRenderer3D>("MeshRenderer3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            MeshRenderer3D {
                material: MaterialId(material_id),
                ..Default::default()
            },
        );
        world.insert_resource(server);
        world.insert_resource(MaterialStore::new());

        let mut system = sync_referenced_material_assets.into_system();
        system.initialize(&mut world);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            system.run(&mut world);
            if world
                .resource::<MaterialStore>()
                .contains(MaterialId(material_id))
            {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn imported_pbr_material_hydrates_into_the_store() {
        assert!(imported_material_reaches_store(MaterialPipeline::Pbr));
    }

    #[test]
    fn imported_unlit_material_hydrates_into_the_store() {
        assert!(imported_material_reaches_store(MaterialPipeline::Unlit));
    }

    #[test]
    fn imported_stylized_material_hydrates_into_the_store() {
        assert!(imported_material_reaches_store(MaterialPipeline::Stylized));
    }
}
