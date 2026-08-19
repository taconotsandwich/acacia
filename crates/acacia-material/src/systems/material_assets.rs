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
mod tests {
    use super::*;
    use crate::loader::{MaterialLoader, PbrMaterialLoader, StylizedMaterialLoader};
    use acacia_asset::{
        hash_bytes, AssetKey, ImportActionIdentity, ImportExecuteRequest, ImportPrimaryInput,
        ImportTarget, ImporterActionIdentity, ImporterImplementation, ImporterSettings,
    };
    use acacia_ecs::{IntoSystem, System, World};
    use acacia_loader::{
        Catalog, CatalogEntry, Compression, GroupDescriptor, GroupId, MemoryProvider,
    };
    use acacia_model_import::{
        emit_model, MaterialCore, MaterialPipeline, ModelDocument, ModelImportSettings,
        ModelMaterial, PassthroughEncoder,
    };
    use acacia_render3d::MaterialId;
    use std::sync::{Arc, Mutex};
    use tracing::field::Field;
    use tracing::subscriber::{set_default, DefaultGuard};
    use tracing::{Event, Subscriber};
    use tracing_subscriber::layer::{Context, SubscriberExt};
    use tracing_subscriber::Layer;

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

    /// Captures every `WARN` event on the current thread so a diagnostic can
    /// be asserted on rather than eyeballed.
    #[derive(Clone, Default)]
    struct WarnCapture {
        events: Arc<Mutex<Vec<String>>>,
    }

    impl<S: Subscriber> Layer<S> for WarnCapture {
        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            if *event.metadata().level() != tracing::Level::WARN {
                return;
            }
            struct Visit(String);
            impl tracing::field::Visit for Visit {
                fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                    use std::fmt::Write as _;
                    let _ = write!(self.0, "{}={:?} ", field.name(), value);
                }
            }
            let mut visit = Visit(String::new());
            event.record(&mut visit);
            self.events.lock().unwrap().push(visit.0);
        }
    }

    fn install_warn_capture() -> (WarnCapture, DefaultGuard) {
        let capture = WarnCapture::default();
        let subscriber = tracing_subscriber::registry().with(capture.clone());
        let guard = set_default(subscriber);
        (capture, guard)
    }

    /// Runs the model importer over a one-material model and returns what it
    /// published for that material: the asset id, the catalog type name, and
    /// the compiled artifact bytes read back off disk. Nothing here stands in
    /// for the importer, so both halves of an import -- the name a material is
    /// catalogued under and the bytes its artifact holds -- are the real ones.
    fn emitted_material(pipeline: MaterialPipeline) -> (AssetId, String, Vec<u8>) {
        let core = match pipeline {
            MaterialPipeline::Pbr => MaterialCore::Pbr {
                metallic: 0.25,
                roughness: 0.75,
                emissive_color: [0.0, 0.0, 0.0],
            },
            MaterialPipeline::Unlit => MaterialCore::Unlit,
            MaterialPipeline::Stylized => MaterialCore::Stylized {
                shade_color: [0.4, 0.4, 0.5, 1.0],
                rim_color: [1.0, 1.0, 1.0, 1.0],
                outline_color: [0.0, 0.0, 0.0, 1.0],
                shadow_strength: 0.8,
                shadow_threshold: 0.5,
                shadow_softness: 0.1,
                matcap_strength: 0.0,
                rim_strength: 0.3,
                rim_width: 0.25,
                outline_width: 0.02,
            },
        };
        let document = ModelDocument {
            materials: vec![ModelMaterial {
                core,
                ..ModelMaterial::default()
            }],
            diagnostics_name: "material-hydration".to_string(),
            ..ModelDocument::default()
        };

        let source_path = "/assets/hero.fbx";
        let identity = ImportActionIdentity::new(
            ImportPrimaryInput::new(
                AssetId::new(),
                AssetKey::project("assets/hero.fbx").unwrap(),
                hash_bytes(source_path.as_bytes()),
            )
            .unwrap(),
            Vec::new(),
            Vec::new(),
            ImporterSettings::empty(),
            ImportTarget::default(),
            ImporterActionIdentity::new(
                "material-hydration",
                "test",
                "test",
                "acacia-model-import",
                "acacia-test-engine",
                ImporterImplementation::BuiltIn,
            )
            .unwrap(),
        )
        .unwrap();

        let output_dir = tempfile::tempdir().expect("import output directory");
        let ctx = ImportExecuteRequest::new(
            identity,
            source_path,
            output_dir.path().to_string_lossy(),
            "/assets",
        )
        .unwrap();
        let result = emit_model(
            &ctx,
            &document,
            &ModelImportSettings::default(),
            &PassthroughEncoder,
        )
        .expect("the model importer emits the document");

        // With no meshes and no skeleton the sole material takes the primary
        // asset id, so it is the one output carrying no sub-asset fragment.
        let material = result
            .outputs
            .iter()
            .find(|output| output.subasset.is_none())
            .expect("a materials-only model makes material 0 the primary output");
        let bytes = std::fs::read(&material.output_path).expect("the material artifact is written");
        (material.asset_id, material.type_name.clone(), bytes)
    }

    /// A world holding one renderer that references `material_id`, and a
    /// server that serves `body` for it under the catalog type name
    /// `type_name`, with every material loader registered.
    fn material_world(material_id: AssetId, type_name: String, body: Vec<u8>) -> World {
        let catalog = SingleEntryCatalog {
            entries: vec![CatalogEntry {
                asset_id: material_id,
                type_name,
                content_group: GroupId(1),
                offset: 0,
                compressed_size: body.len() as u32,
                uncompressed_size: body.len() as u32,
                dependencies: Vec::new(),
                keys: vec!["project://assets/hero.fbx".to_string()],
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
        world
    }

    /// Drives the real hydration system over the material the importer just
    /// emitted, published under the catalog type name the importer chose.
    ///
    /// Returns whether `MaterialStore` ever received the material.
    fn imported_material_reaches_store(pipeline: MaterialPipeline) -> bool {
        let (material_id, type_name, body) = emitted_material(pipeline);
        let mut world = material_world(material_id, type_name, body);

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

    /// A material catalogued under a name no loader claims is skipped for as
    /// long as the entity is drawn. The system names it -- the id and the
    /// string it was catalogued under -- exactly once, however many frames run.
    #[test]
    fn an_unclaimed_material_catalog_type_name_is_reported_once() {
        let material_id = AssetId::new();
        let (_, _, body) = emitted_material(MaterialPipeline::Pbr);
        let mut world =
            material_world(material_id, "acacia.material.holographic".to_string(), body);

        let mut system = sync_referenced_material_assets.into_system();
        system.initialize(&mut world);

        let (capture, guard) = install_warn_capture();
        for _ in 0..8 {
            system.run(&mut world);
        }
        drop(guard);

        assert!(!world
            .resource::<MaterialStore>()
            .contains(MaterialId(material_id)));
        let warnings = capture.events.lock().unwrap().clone();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains(&material_id.to_string())
                && warnings[0].contains("acacia.material.holographic"),
            "{warnings:?}"
        );
    }

    /// A material with no catalog entry at all cannot be told apart from an
    /// unclaimed one by the renderer, and is just as invisible, so it is
    /// reported too -- and just as sparingly.
    #[test]
    fn a_material_absent_from_the_catalog_is_reported_once() {
        let material_id = AssetId::new();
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
        world.insert_resource(AssetServer::new());
        world.insert_resource(MaterialStore::new());

        let mut system = sync_referenced_material_assets.into_system();
        system.initialize(&mut world);

        let (capture, guard) = install_warn_capture();
        for _ in 0..8 {
            system.run(&mut world);
        }
        drop(guard);

        let warnings = capture.events.lock().unwrap().clone();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains(&material_id.to_string()),
            "{warnings:?}"
        );
    }
}
