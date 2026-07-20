//! Production skybox cubemap loader coverage.
//!
//! Drives `load_skybox_cubemap` (the system registered by `PbrPlugin`)
//! end-to-end: the six face images named by `SkyboxCubemapConfig` resolve
//! through a real `AssetServer` catalog, the 6-layer cube texture is
//! created and uploaded on a real GPU device, and the enabled `Skybox`
//! plus `SkyboxPipelineRes` appear as world resources. Removing the config
//! tears the skybox back down.
//!
//! These tests require a GPU adapter and intentionally do NOT skip:
//! `GpuDevice::new` is unwrapped so a missing adapter fails loudly rather
//! than passing vacuously.

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, TextureHandle, TextureStore};
use acacia_image::{Image, ImageLoader, ATEX_MAGIC, ATEX_V1};
use acacia_loader::{AssetServer, HandleState, MemoryProvider, TomlCatalog};
use acacia_material::{
    load_skybox_cubemap, CameraUniformBuffer, SkyboxCubemapConfig, SkyboxLoadState,
    SkyboxPipelineRes,
};
use acacia_render::skybox::Skybox;
use acacia_render::RenderTargetSettings;

const FACE_SIZE: u32 = 4;

/// Minimal single-mip RGBA8 ATEX payload (the engine's imported texture
/// format) so the faces exercise the same decode path as built projects.
fn atex_rgba8(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&ATEX_V1.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(width * height * 4).to_le_bytes());
    for _ in 0..(width * height) {
        bytes.extend_from_slice(&rgba);
    }
    bytes
}

/// Asset server whose catalog maps `sky/<face>.tex` keys to in-memory
/// ATEX faces.
fn face_server(face_keys: &[String; 6]) -> AssetServer {
    let mut catalog_toml = String::from("schema = 1\n");
    let mut provider = MemoryProvider::new();
    for (index, key) in face_keys.iter().enumerate() {
        let id = AssetId::new();
        let bytes = atex_rgba8(FACE_SIZE, FACE_SIZE, [index as u8 * 40, 64, 128, 255]);
        catalog_toml.push_str(&format!(
            r#"
[[groups]]
id = {group}
file = "face{index}.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "Image"
content_group = {group}
offset = 0
compressed_size = {len}
uncompressed_size = {len}
keys = ["{key}"]
"#,
            group = index + 1,
            len = bytes.len(),
        ));
        provider.insert(id, bytes);
    }

    let mut server = AssetServer::new();
    server.register_loader(ImageLoader);
    server.add_catalog(TomlCatalog::from_toml(&catalog_toml).expect("valid catalog"));
    server.add_provider(provider);
    server
}

#[test]
fn skybox_cubemap_builds_from_face_assets_and_tears_down() {
    let gpu = GpuDevice::new(None).expect("a GPU adapter is required for the skybox loader test");
    let mut buffers = BufferStore::new();
    let mut bind_groups = BindGroupStore::new();
    let camera_ub = CameraUniformBuffer::new(&gpu, &mut buffers, &mut bind_groups);

    let face_keys: [String; 6] =
        std::array::from_fn(|i| format!("project://assets/sky/face{i}.tex"));
    let server = face_server(&face_keys);
    let face_handles: [_; 6] = std::array::from_fn(|index| {
        server
            .load_key::<Image>(&face_keys[index])
            .expect("skybox face key resolves")
    });

    let mut world = World::new();
    world.insert_resource(server);
    world.insert_resource(gpu);
    world.insert_resource(TextureStore::new());
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    world.insert_resource(camera_ub);
    world.insert_resource(RenderTargetSettings::default());
    world.insert_resource(SkyboxLoadState::default());
    world.insert_resource(SkyboxCubemapConfig {
        faces: face_keys.clone(),
        intensity: 1.25,
    });

    // Face loads complete on background threads; tick the system until the
    // skybox appears.
    let start = std::time::Instant::now();
    while !world
        .get_resource::<Skybox>()
        .is_some_and(|skybox| skybox.enabled)
    {
        load_skybox_cubemap(&mut world);
        if let Some((index, handle)) = face_handles.iter().enumerate().find(|(_, handle)| {
            matches!(handle.state(), HandleState::Failed | HandleState::Missing)
        }) {
            let detail = handle.error().map_or_else(
                || format!("{:?}", handle.state()),
                |error| error.to_string(),
            );
            panic!(
                "skybox face \"{}\" failed to load: {detail}",
                face_keys[index]
            );
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("skybox cubemap did not build within 10s");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let skybox = world.get_resource::<Skybox>().unwrap();
    assert!(skybox.enabled);
    assert_ne!(skybox.cubemap, TextureHandle::PLACEHOLDER);
    assert_eq!(skybox.intensity, 1.25);
    assert!(world.get_resource::<SkyboxPipelineRes>().is_some());

    let cubemap = skybox.cubemap;
    let textures = world.get_resource::<TextureStore>().unwrap();
    let size = textures.size(cubemap).expect("cubemap texture is live");
    assert_eq!(size.depth_or_array_layers, 6);
    assert_eq!(size.width, FACE_SIZE);
    assert_eq!(size.height, FACE_SIZE);

    // An unchanged config is a per-frame no-op: the same handle stays live.
    load_skybox_cubemap(&mut world);
    let skybox = world.get_resource::<Skybox>().unwrap();
    assert_eq!(skybox.cubemap, cubemap);

    // Removing the config (skybox feature dropped or faces cleared) tears
    // the cubemap down and disables the skybox.
    world.remove_resource::<SkyboxCubemapConfig>();
    load_skybox_cubemap(&mut world);
    let skybox = world.get_resource::<Skybox>().unwrap();
    assert!(!skybox.enabled);
    assert!(world.get_resource::<SkyboxPipelineRes>().is_none());
    let textures = world.get_resource::<TextureStore>().unwrap();
    assert!(textures.size(cubemap).is_err());
}
