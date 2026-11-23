//! A project material compiled and baked the way a project build bakes it,
//! and loaded through the app's asset server.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::{Asset, AssetId};
use acacia_gpu::GpuDevice;
use acacia_loader::{AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId};
use acacia_material::shader_registry::surface_shader_contract;
use acacia_render::material::{
    MATERIAL_INSTANCE_SCHEMA, MATERIAL_SHADER_SCHEMA, MaterialInstance, MaterialInstanceDescriptor, MaterialShader,
    MaterialShaderDescriptor,
};
use acacia_render3d::MaterialId;
use acacia_rendering_shader_aot::{compile_material_instance_descriptor, compile_material_shader_descriptor};
use acacia_shader::{Shader, ShaderLibrary, ShaderLoader, ShaderVariantCache};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};
use serde_json::{Value, json};

use super::shader_backend;

/// Load a project material into `app`: the material shader `descriptor`
/// describes, drawn by `wgsl`, and the instance of it `instance` describes,
/// each without its schema or the asset it references. Both are compiled and
/// the shader baked the way a project build does it, the project's shaders
/// joined to the app's, and the assets loaded through the app's asset
/// server. Returns the instance.
pub(super) fn load_project_material(
    app: &mut App,
    mut descriptor: Value,
    mut instance: Value,
    wgsl: String,
) -> MaterialId {
    let wgsl_id = AssetId::new();
    descriptor["schema"] = json!(MATERIAL_SHADER_SCHEMA);
    descriptor["shader"] = json!(wgsl_id);
    let descriptor: MaterialShaderDescriptor = serde_json::from_value(descriptor).unwrap();
    let source = ProjectShaderSource {
        surface: acacia_material::surface_variants::SurfaceShaderKind::declared(&descriptor.render)
            .map(surface_shader_contract),
        library_key: format!("project://{wgsl_id}"),
        virtual_path: format!("assets/shaders/{wgsl_id}.wgsl"),
        source: wgsl,
    };
    let material_shader = compile_material_shader_descriptor(&descriptor, &source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let gpu = app.world.resource::<GpuDevice>().clone();
    let (project, built) = build_player_shader_library(
        &[],
        std::slice::from_ref(&source),
        &[],
        &[shader_backend(&gpu)],
        None,
        &|| false,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    // The app's shaders and the project's, as a project build packs them.
    let library = {
        let shaders = app.world.resource::<ShaderVariantCache>();
        ShaderLibrary::from_packages(
            shaders
                .library()
                .iter()
                .chain(project.iter())
                .map(|(key, package)| (key.clone(), package.clone())),
        )
        .unwrap()
    };
    app.world.insert_resource(ShaderVariantCache::new(Arc::new(library)));
    let shader = built.into_iter().find_map(|built| built.asset).unwrap();

    let material_shader_id = AssetId::new();
    instance["schema"] = json!(MATERIAL_INSTANCE_SCHEMA);
    instance["shader"] = json!(material_shader_id);
    let instance_descriptor: MaterialInstanceDescriptor = serde_json::from_value(instance).unwrap();
    let instance = compile_material_instance_descriptor(&instance_descriptor, material_shader_id, &material_shader)
        .unwrap_or_else(|error| panic!("{error}"));

    let instance_id = AssetId::new();
    let shader_id = material_shader.shader.id();
    let server = app.world.resource_mut::<AssetServer>();
    server.register_loader(ShaderLoader);
    server.add_catalog(ProjectCatalog(vec![
        entry::<Shader>(shader_id, &format!("assets/shaders/{wgsl_id}.wgsl")),
        entry::<MaterialShader>(
            material_shader_id,
            &format!("assets/shaders/{material_shader_id}.acaciadata"),
        ),
        entry::<MaterialInstance>(instance_id, &format!("assets/materials/{instance_id}.acaciadata")),
    ]));
    // Each after what it depends on, so each load completes in one pass.
    server.load_from_bytes::<Shader>(shader_id, &acacia_shader::engine::encode_shader(&shader).unwrap());
    server.load_from_bytes::<MaterialShader>(material_shader_id, &baked(&material_shader));
    server.process_dependencies();
    server.load_from_bytes::<MaterialInstance>(instance_id, &baked(&instance));
    server.process_dependencies();
    MaterialId(instance_id)
}

/// `value` in the binary form a project build bakes an asset in.
fn baked<T: serde::Serialize>(value: &T) -> Vec<u8> {
    acacia_binary::binary_value::encode(&acacia_binary::to_value(value).unwrap()).unwrap()
}

/// The catalog entry naming the asset `id` of type `T` at the project path
/// `path`.
fn entry<T: Asset>(id: AssetId, path: &str) -> CatalogEntry {
    CatalogEntry {
        asset_id: id,
        type_name: T::TYPE_NAME.to_string(),
        content_group: GroupId(0),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: Vec::new(),
        keys: vec![format!("project://{path}")],
        labels: Vec::new(),
    }
}

/// The catalog of a project build holding only its entries, whose payloads
/// the test loads itself.
struct ProjectCatalog(Vec<CatalogEntry>);

impl Catalog for ProjectCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.0.iter().find(|entry| entry.asset_id == id)
    }

    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.0
            .iter()
            .find(|entry| entry.keys.iter().any(|entry_key| entry_key == key))
    }

    fn resolve_label(&self, _label: &str) -> Vec<&CatalogEntry> {
        Vec::new()
    }

    fn group_descriptor(&self, _id: GroupId) -> Option<&GroupDescriptor> {
        None
    }

    fn all_entries(&self) -> &[CatalogEntry] {
        &self.0
    }
}
