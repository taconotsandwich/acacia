use acacia_core::engine::ToGlam;
use std::sync::Arc;

use acacia_core::AssetRef;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_material::{AuthoredMaterialAsset, PbrMaterial};
use acacia_render::material::{MaterialShader, MaterialShaderLoader};
use glam::Vec4;

use super::*;

struct SingleEntryCatalog(acacia_loader::CatalogEntry, acacia_loader::GroupDescriptor);

impl acacia_loader::Catalog for SingleEntryCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&acacia_loader::CatalogEntry> {
        (self.0.asset_id == id).then_some(&self.0)
    }

    fn resolve_key(&self, _key: &str) -> Option<&acacia_loader::CatalogEntry> {
        None
    }

    fn resolve_label(&self, _label: &str) -> Vec<&acacia_loader::CatalogEntry> {
        Vec::new()
    }

    fn group_descriptor(&self, id: acacia_loader::GroupId) -> Option<&acacia_loader::GroupDescriptor> {
        (self.1.id == id).then_some(&self.1)
    }

    fn all_entries(&self) -> &[acacia_loader::CatalogEntry] {
        std::slice::from_ref(&self.0)
    }
}

fn asset_server_with_entry(asset_id: AssetId, type_name: &str) -> AssetServer {
    let mut server = AssetServer::new();
    let group_id = acacia_loader::GroupId(0);
    server.add_catalog(SingleEntryCatalog(
        acacia_loader::CatalogEntry {
            asset_id,
            type_name: type_name.to_string(),
            content_group: group_id,
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: Vec::new(),
            keys: vec!["project://assets/materials/body.acaciadata".to_string()],
            labels: Vec::new(),
        },
        acacia_loader::GroupDescriptor {
            id: group_id,
            file: "memory".to_string(),
            compression: acacia_core::PackCompression::None,
            always_loaded: false,
        },
    ));
    server
}

fn push_str32(buf: &mut Vec<u8>, value: &str) {
    buf.extend_from_slice(&(value.len() as u32).to_le_bytes());
    buf.extend_from_slice(value.as_bytes());
}

fn minimal_shader_bytes(key: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ACSA");
    bytes.extend_from_slice(&0u32.to_le_bytes());
    push_str32(&mut bytes, key);
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.push(0);
    bytes
}

fn minimal_material_shader_bytes(shader_id: AssetId) -> Vec<u8> {
    const TAG_STRING: u8 = 0;
    const TAG_INTEGER: u8 = 1;
    const TAG_ARRAY: u8 = 5;
    const TAG_TABLE: u8 = 6;

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"AVAL");
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.push(TAG_TABLE);
    bytes.extend_from_slice(&9u32.to_le_bytes());

    for (key, fill) in [
        ("abi_digest", 1i64),
        ("descriptor_digest", 3i64),
        ("interface_digest", 2i64),
    ] {
        push_str32(&mut bytes, key);
        bytes.push(TAG_ARRAY);
        bytes.extend_from_slice(&32u32.to_le_bytes());
        for _ in 0..32 {
            bytes.push(TAG_INTEGER);
            bytes.extend_from_slice(&fill.to_le_bytes());
        }
    }
    for key in ["passes", "properties", "samplers"] {
        push_str32(&mut bytes, key);
        bytes.push(TAG_ARRAY);
        bytes.extend_from_slice(&0u32.to_le_bytes());
    }
    push_str32(&mut bytes, "shader");
    bytes.push(TAG_STRING);
    push_str32(&mut bytes, &shader_id.to_string());
    push_str32(&mut bytes, "uniform_size");
    bytes.push(TAG_INTEGER);
    bytes.extend_from_slice(&0i64.to_le_bytes());
    push_str32(&mut bytes, "uniform_visibility");
    bytes.push(TAG_STRING);
    push_str32(&mut bytes, "");
    bytes
}

fn load_shader_from_bytes<T: Asset>(
    server: &AssetServer,
    _witness: fn(&MaterialShader) -> AssetRef<T>,
    id: AssetId,
    bytes: &[u8],
) -> Handle<T> {
    server.load_from_bytes::<T>(id, bytes)
}

fn authored_material_asset() -> AuthoredMaterialAsset {
    acacia_editor_protocol::ensure_editor_registry_with(crate::register);
    let mut app = acacia_rendering_editor::viewport_world::build_editor_viewport_app_with_gpu(None);
    let server = app
        .world
        .remove_resource::<AssetServer>()
        .expect("viewport app installs AssetServer");
    let shader_asset_id = AssetId::new();
    let material_shader_id = AssetId::new();
    let shader_handle = load_shader_from_bytes(
        &server,
        |shader| shader.shader,
        shader_asset_id,
        &minimal_shader_bytes("project://materials/test.wgsl"),
    );
    let shader_asset = shader_handle.get().expect("minimal ACSA shader decodes synchronously");
    let mut ctx = LoadContext::new(material_shader_id);
    let material_shader = MaterialShaderLoader
        .load(&minimal_material_shader_bytes(shader_asset_id), &mut ctx)
        .expect("minimal MaterialShader decodes");
    let instance = acacia_render::engine::material_instance_from_data(acacia_render::engine::MaterialInstanceData {
        surface: None,
        shader: AssetRef::new(material_shader_id),
        shader_descriptor_digest: [3; 32],
        value_digest: [4; 32],
        uniform_words: Vec::new(),
        textures: Vec::new(),
    });
    AuthoredMaterialAsset::new(Arc::new(instance), Arc::new(material_shader), shader_asset, Vec::new())
}

/// A world holding the renderer components and the material store the
/// placeholders write into.
fn preview_world() -> World {
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world.insert_resource(MaterialStore::new());
    world
}

#[test]
fn unresolved_renderers_get_preview_placeholder_geometry() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material = MaterialId(AssetId::new());
    world.add_component(entity, MeshRenderer::default().with_material(material.into()));

    inject_placeholder_geometry(&mut world);

    let filter = world
        .get_component::<MeshFilter>(entity)
        .expect("placeholder mesh filter should be added");
    assert!(acacia_render3d::engine::mesh_filter_handle(&filter).get().is_some());
    let store = world
        .get_resource::<MaterialStore>()
        .expect("the world has a material store");
    let light = store
        .get::<UnlitMaterial>(material)
        .expect("an unlit placeholder")
        .base_color()
        .to_linear();
    assert!(
        light.to_glam().abs_diff_eq(Vec4::new(0.85, 0.45, 0.25, 1.0), 1e-6),
        "{light}"
    );
}

#[test]
fn unresolved_skinned_renderers_lose_the_skinned_marker() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material = MaterialId(AssetId::new());
    world.add_component(entity, MeshRenderer::default().with_material(material.into()));
    world.add_component(entity, SkinnedMeshRenderer::default());

    inject_placeholder_geometry(&mut world);

    // Draw-list collection sends anything carrying `SkinnedMeshRenderer` down
    // the skinned path only, and that path drops the entity unless the skin's
    // influences match the mesh vertex for vertex. The placeholder cube never
    // will, so leaving the marker on would make the entity vanish instead of
    // standing in.
    assert!(world.get_component::<SkinnedMeshRenderer>(entity).is_none());
    let filter = world
        .get_component::<MeshFilter>(entity)
        .expect("placeholder mesh filter should be added");
    assert!(acacia_render3d::engine::mesh_filter_handle(&filter).get().is_some());
}

#[test]
fn catalogued_authored_material_instances_do_not_get_unlit_placeholders() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material_id = AssetId::new();
    let material = MaterialId(material_id);
    world.insert_resource(asset_server_with_entry(material_id, MaterialInstance::TYPE_NAME));
    world.add_component(entity, MeshRenderer::default().with_material(material.into()));

    inject_placeholder_geometry(&mut world);

    assert!(
        !world
            .get_resource::<MaterialStore>()
            .expect("material store present")
            .contains(material),
        "authored material instances must load via AuthoredMaterialStore rather than taking an unlit placeholder"
    );
}

#[test]
fn loaded_authored_material_instances_do_not_get_unlit_placeholders() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material = MaterialId(AssetId::new());
    let mut authored = AuthoredMaterialStore::new();
    authored.insert(material, authored_material_asset());
    world.insert_resource(authored);
    world.add_component(entity, MeshRenderer::default().with_material(material.into()));

    inject_placeholder_geometry(&mut world);

    assert!(
        !world
            .get_resource::<MaterialStore>()
            .expect("material store present")
            .contains(material),
        "authored materials already in AuthoredMaterialStore must not be replaced by an unlit placeholder"
    );
}

#[test]
fn catalogued_non_authored_materials_still_get_unlit_placeholders() {
    let mut world = preview_world();
    let entity = world.spawn();
    let material_id = AssetId::new();
    let material = MaterialId(material_id);
    world.insert_resource(asset_server_with_entry(material_id, PbrMaterial::TYPE_NAME));
    world.add_component(entity, MeshRenderer::default().with_material(material.into()));

    inject_placeholder_geometry(&mut world);

    assert!(
        world
            .get_resource::<MaterialStore>()
            .expect("material store present")
            .contains(material),
        "unresolved non-authored materials must still receive an unlit placeholder"
    );
}
