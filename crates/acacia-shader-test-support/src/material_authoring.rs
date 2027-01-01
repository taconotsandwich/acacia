//! A project material compiled and baked the way a project build bakes it,
//! and loaded through the app's asset server.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::{AlphaMode, Asset, AssetId};
use acacia_gpu::GpuDevice;
use acacia_image::engine::{texture_format, texture_mip_level};
use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageLoader, Texture};
use acacia_loader::{AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId, Handle};
use acacia_material::shader_registry::surface_shader_contract;
use acacia_render::material::{
    MATERIAL_INSTANCE_SCHEMA, MaterialInstance, MaterialInstanceDescriptor, MaterialShader, MaterialShaderDescriptor,
};
use acacia_rendering_shader_aot::{
    compile_material_instance_descriptor, compile_material_shader_descriptor, declare_material_inputs,
};
use acacia_shader::{Shader, ShaderLibrary, ShaderLoader, ShaderVariantCache};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};
use serde_json::{Value, json};

use crate::shader_backend;

/// Load into `app` the material shader `descriptor`, drawn by `wgsl` as the
/// shader asset the descriptor names, the instance of it `instance`
/// describes without its schema or the asset it references, and the images
/// `textures` the instance reads. Both are compiled and the shader baked the
/// way a project build does it, the project's shaders joined to the app's,
/// and the assets loaded through the app's asset server. Returns the
/// instance.
pub fn load_material(
    app: &mut App,
    descriptor: &MaterialShaderDescriptor,
    mut instance: Value,
    wgsl: String,
    textures: &[Handle<Texture>],
) -> AssetId {
    let wgsl_id = descriptor.shader.id();
    let source = ProjectShaderSource {
        surface: acacia_material::surface_variants::SurfaceShaderKind::declared(&descriptor.render)
            .map(surface_shader_contract),
        library_key: format!("project://{wgsl_id}"),
        virtual_path: format!("assets/shaders/{wgsl_id}.wgsl"),
        source: wgsl,
    };
    let material_shader = compile_material_shader_descriptor(descriptor, &source, &BTreeMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let declared =
        declare_material_inputs(descriptor, &source, &BTreeMap::new()).unwrap_or_else(|error| panic!("{error}"));
    let gpu = app.world.resource::<GpuDevice>().clone();
    let (project, built) = build_player_shader_library(
        &[],
        std::slice::from_ref(&declared),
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
    let mut server = app.world.resource_mut::<AssetServer>();
    server.register_loader(ShaderLoader);
    server.register_loader(ImageLoader);
    let mut entries = vec![
        entry::<Shader>(shader_id, &format!("assets/shaders/{wgsl_id}.wgsl")),
        entry::<MaterialShader>(
            material_shader_id,
            &format!("assets/shaders/{material_shader_id}.acaciadata"),
        ),
        entry::<MaterialInstance>(instance_id, &format!("assets/materials/{instance_id}.acaciadata")),
    ];
    entries.extend(textures.iter().map(|texture| {
        let id = texture.id();
        entry::<Texture>(id, &format!("assets/textures/{id}.acaciadata"))
    }));
    server.add_catalog(ProjectCatalog(entries));
    // Each after what it depends on, so each load completes in one pass.
    for texture in textures {
        server.load_from_bytes::<Texture>(texture.id(), &atex(&texture.get().unwrap()));
    }
    server.load_from_bytes::<Shader>(shader_id, &acacia_shader::engine::encode_shader(&shader).unwrap());
    server.load_from_bytes::<MaterialShader>(material_shader_id, &baked(&material_shader));
    server.process_dependencies();
    server.load_from_bytes::<MaterialInstance>(instance_id, &baked(&instance));
    server.process_dependencies();
    instance_id
}

/// The surface state of a material instance.
pub fn surface(alpha_mode: AlphaMode, double_sided: bool) -> Value {
    json!({
        "alpha_mode": serde_json::to_value(alpha_mode).unwrap(),
        "double_sided": double_sided,
    })
}

/// `texture` in the ATEX form a project build transcodes images to.
fn atex(texture: &Texture) -> Vec<u8> {
    let mut bytes = ATEX_MAGIC.to_vec();
    let header = [
        ATEX_VERSION,
        texture.width(),
        texture.height(),
        texture_format(texture).stable_id(),
        texture.mip_level_count(),
    ];
    for word in header {
        bytes.extend(word.to_le_bytes());
    }
    for level in 0..texture.mip_level_count() {
        let data = texture_mip_level(texture, level).unwrap().data;
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
    }
    bytes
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
