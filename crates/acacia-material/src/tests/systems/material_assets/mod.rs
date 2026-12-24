use super::*;
use crate::loader::{MaterialLoader, PbrMaterialLoader, StylizedMaterialLoader};
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportExecuteRequest, ImportPrimaryInput, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, hash_bytes,
};
use acacia_core::{MaterialPipelineKind, PackCompression};
use acacia_ecs::{Active, Component, IntoSystem, System, World};
use acacia_loader::{Catalog, CatalogEntry, GroupDescriptor, GroupId, MemoryProvider};
use acacia_model_import::{
    MaterialCore, ModelDocument, ModelImportSettings, ModelMaterial, PassthroughEncoder, emit_model,
};
use acacia_render3d::{BillboardRenderer, Decal, MaterialId};
use std::sync::{Arc, Mutex};
use tracing::field::Field;
use tracing::subscriber::{DefaultGuard, set_default};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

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
fn emitted_material(pipeline: MaterialPipelineKind) -> (AssetId, String, Vec<u8>) {
    let core = match pipeline {
        MaterialPipelineKind::Pbr => MaterialCore::Pbr {
            metallic: 0.25,
            roughness: 0.75,
            emissive_color: [0.0, 0.0, 0.0],
        },
        MaterialPipelineKind::Unlit => MaterialCore::Unlit,
        MaterialPipelineKind::Lit => unreachable!("model import emits Unlit, Pbr, or Stylized"),
        MaterialPipelineKind::Stylized => MaterialCore::Stylized {
            shade_color: acacia_core::Color::new(0.4, 0.4, 0.5, 1.0),
            rim_color: acacia_core::Color::WHITE,
            outline_color: acacia_core::Color::BLACK,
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
    let ctx = ImportExecuteRequest::new(identity, source_path, output_dir.path().to_string_lossy(), "/assets").unwrap();
    let result = emit_model(&ctx, &document, &ModelImportSettings::default(), &PassthroughEncoder)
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

/// A world holding one mesh renderer that references `material_id`, and the
/// server of [`served_world`].
fn material_world(material_id: AssetId, type_name: String, body: Vec<u8>) -> World {
    let mut world = served_world(material_id, type_name, body);
    world.register_component::<MeshRenderer>("MeshRenderer");
    let entity = world.spawn();
    world.add_component(entity, MeshRenderer::default().with_material(MaterialId(material_id)));
    world
}

/// A world holding a server that serves `body` for `material_id` under the
/// catalog type name `type_name`, with every material loader registered.
fn served_world(material_id: AssetId, type_name: String, body: Vec<u8>) -> World {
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
            compression: PackCompression::None,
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
    world.insert_resource(server);
    world.insert_resource(MaterialStore::new());
    world
}

/// Drives the real hydration system over the material the importer just
/// emitted, published under the catalog type name the importer chose.
///
/// Returns whether `MaterialStore` ever received the material.
fn imported_material_reaches_store(pipeline: MaterialPipelineKind) -> bool {
    let (material_id, type_name, body) = emitted_material(pipeline);
    reaches_store(&mut material_world(material_id, type_name, body), material_id)
}

/// Run the hydration system until `MaterialStore` holds `material_id`;
/// whether it did before the deadline.
fn reaches_store(world: &mut World, material_id: AssetId) -> bool {
    let mut system = sync_referenced_material_assets.into_system();
    system.initialize(world);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        system.run(world);
        if world.resource::<MaterialStore>().contains(MaterialId(material_id)) {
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
    assert!(imported_material_reaches_store(MaterialPipelineKind::Pbr));
}

#[test]
fn imported_unlit_material_hydrates_into_the_store() {
    assert!(imported_material_reaches_store(MaterialPipelineKind::Unlit));
}

#[test]
fn imported_stylized_material_hydrates_into_the_store() {
    assert!(imported_material_reaches_store(MaterialPipelineKind::Stylized));
}

fn billboard(material_id: AssetId) -> BillboardRenderer {
    BillboardRenderer::default().with_material(MaterialId(material_id))
}

fn decal(material_id: AssetId) -> Decal {
    Decal::default().with_material(material_id)
}

/// Whether `renderer`, the only one in its world, loads the PBR material it
/// names, both active and inactive.
fn loads_its_material<R: Component>(name: &'static str, renderer: fn(AssetId) -> R) {
    for active in [true, false] {
        let (material_id, type_name, body) = emitted_material(MaterialPipelineKind::Pbr);
        let mut world = served_world(material_id, type_name, body);
        world.register_component::<R>(name);
        let entity = world.spawn();
        world.add_component(entity, renderer(material_id));
        world.set_active(entity, active);
        assert!(reaches_store(&mut world, material_id), "{name}, active: {active}");
    }
}

#[test]
fn a_billboard_loads_its_material_without_a_mesh_renderer() {
    loads_its_material("BillboardRenderer", billboard);
}

#[test]
fn a_decal_loads_its_material_without_a_mesh_renderer() {
    loads_its_material("Decal", decal);
}

/// Whether a run over `renderer` alone asks the server for the project
/// material it names.
fn requests_project_material<R: Component>(name: &'static str, renderer: fn(AssetId) -> R) -> bool {
    let material_id = AssetId::new();
    let type_name = <MaterialInstance as Asset>::TYPE_NAME.to_string();
    let mut world = served_world(material_id, type_name, Vec::new());
    world.insert_resource(AuthoredMaterialStore::new());
    world.register_component::<R>(name);
    let entity = world.spawn();
    world.add_component(entity, renderer(material_id));
    let mut system = sync_referenced_material_assets.into_system();
    system.initialize(&mut world);
    system.run(&mut world);
    let server = world.resource::<AssetServer>();
    server.get_handle::<MaterialInstance>(material_id).is_some()
}

#[test]
fn a_billboard_requests_its_project_material_and_a_decal_which_draws_none_does_not() {
    assert!(requests_project_material("BillboardRenderer", billboard));
    assert!(!requests_project_material("Decal", decal));
}

/// A decal draws a plain surface where it has no material, so the default
/// one, which names no catalogued material, is nothing to report.
#[test]
fn a_decal_without_a_material_is_not_reported() {
    let mut world = World::new();
    world.register_component::<Decal>("Decal");
    let entity = world.spawn();
    world.add_component(entity, Decal::default());
    world.insert_resource(AssetServer::new());
    world.insert_resource(MaterialStore::new());
    let mut system = sync_referenced_material_assets.into_system();
    system.initialize(&mut world);

    let (capture, guard) = install_warn_capture();
    system.run(&mut world);
    drop(guard);

    let warnings = capture.events.lock().unwrap().clone();
    assert!(warnings.is_empty(), "{warnings:?}");
}

/// A material catalogued under a name no loader claims is skipped for as
/// long as the entity is drawn. The system names it -- the id and the
/// string it was catalogued under -- exactly once, however many frames run.
#[test]
fn an_unclaimed_material_catalog_type_name_is_reported_once() {
    let material_id = AssetId::new();
    let (_, _, body) = emitted_material(MaterialPipelineKind::Pbr);
    let mut world = material_world(material_id, "acacia.material.holographic".to_string(), body);

    let mut system = sync_referenced_material_assets.into_system();
    system.initialize(&mut world);

    let (capture, guard) = install_warn_capture();
    for _ in 0..8 {
        system.run(&mut world);
    }
    drop(guard);

    assert!(!world.resource::<MaterialStore>().contains(MaterialId(material_id)));
    let warnings = capture.events.lock().unwrap().clone();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains(&material_id.to_string()) && warnings[0].contains("acacia.material.holographic"),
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
    world.register_component::<MeshRenderer>("MeshRenderer");
    let entity = world.spawn();
    world.add_component(entity, MeshRenderer::default().with_material(MaterialId(material_id)));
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
    assert!(warnings[0].contains(&material_id.to_string()), "{warnings:?}");
}

#[test]
fn static_batch_material_hydrates_without_a_mesh_renderer() {
    use acacia_render3d::{
        InstanceData, InstanceRange, StaticInstanceBatch, StaticInstanceBatches, StaticInstanceOwner,
    };
    use bytemuck::Zeroable;
    let (material_id, type_name, body) = emitted_material(MaterialPipelineKind::Unlit);
    let mut world = material_world(material_id, type_name, body);
    let mut renderers = Vec::new();
    world.query_each::<acacia_core::Entity, Active, acacia_ecs::With<MeshRenderer>>(|entity| renderers.push(entity));
    for entity in renderers {
        assert!(world.remove_component::<MeshRenderer>(entity));
    }
    let owner = StaticInstanceOwner {
        entity: world.spawn(),
        key: 0,
    };
    let mut batches = StaticInstanceBatches::new();
    batches.insert(
        owner,
        vec![InstanceData {
            model_matrix: glam::Mat4::IDENTITY.to_cols_array_2d(),
            previous_model_matrix: glam::Mat4::IDENTITY.to_cols_array_2d(),
            ..InstanceData::zeroed()
        }],
        vec![StaticInstanceBatch {
            mesh: acacia_loader::Handle::<acacia_mesh::Mesh>::new(AssetId::new()),
            material: MaterialId(material_id),
            range: InstanceRange { first: 0, count: 1 },
            bounds: acacia_core::Aabb3D::new(glam::Vec3::splat(-0.5), glam::Vec3::splat(0.5)),
            casts_shadows: true,
        }],
    );
    world.insert_resource(batches);
    let mut system = sync_referenced_material_assets.into_system();
    system.initialize(&mut world);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        system.run(&mut world);
        if world
            .resource::<MaterialStore>()
            .get::<UnlitMaterial>(MaterialId(material_id))
            .is_some()
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "a static batch loads its material without a mesh renderer"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
