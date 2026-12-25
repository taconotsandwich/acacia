use acacia_binary::{Table, Value};
use acacia_core::engine::texture_ref_from_parts;
use acacia_core::{AssetRef, TextureColorSpace};
use acacia_gpu::TextureFormat;
use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat, ImageLoader};
use acacia_rhi::{GraphicsLimits, TextureFormatCapabilities, TextureFormatFeatures, TextureUsages};

use super::*;
use crate::render_texture_asset::RenderTextureAssetLoader;
use crate::timestamp_test_support::Fixture;

/// A 2x2 RGBA8 ATEX texture with one level.
fn atex() -> Vec<u8> {
    let data = [255u8; 16];
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&ImageFormat::Rgba8.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&data);
    bytes
}

/// A render texture asset of `width` by `height` texels in the first color
/// format.
fn render_texture_asset(width: i64, height: i64) -> Vec<u8> {
    acacia_binary::binary_value::encode(&Value::Table(Table::from_iter([
        ("width".into(), Value::Integer(width)),
        ("height".into(), Value::Integer(height)),
        ("format".into(), Value::Integer(0)),
    ])))
    .unwrap()
}

fn asset_server() -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(ImageLoader);
    server.register_loader(RenderTextureAssetLoader);
    server
}

/// A world holding `gpu`, an empty texture store, both texture registries
/// and an asset server that loads images and render texture assets.
fn world_with(gpu: GpuDevice) -> World {
    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(TextureStore::new());
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(RenderTextureRegistry::new());
    world.insert_resource(asset_server());
    world
}

/// A test device that samples and fills RGBA8 textures in either color space.
fn sampling_device() -> Fixture {
    let allowed_usages = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    let formats = [
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        acacia_rhi::TextureFormat::Rgba8Unorm,
    ]
    .map(|format| TextureFormatCapabilities {
        format,
        allowed_usages,
        features: TextureFormatFeatures::empty(),
    });
    Fixture::with_formats(formats.to_vec())
}

fn resolve(world: &mut World, texture: TextureRef) -> Result<GpuTextureId, TextureResolveError> {
    resolve_sampled(world, texture, TextureColorSpace::Srgb)
}

#[test]
fn the_nil_reference_resolves_to_no_texture() {
    assert_eq!(
        resolve(&mut World::new(), TextureRef::nil()),
        Err(TextureResolveError::Nil)
    );
}

#[test]
fn a_render_texture_resolves_to_its_registry_color_target_every_time() {
    let Fixture { gpu, raw: _raw } = Fixture::with_resources();
    let mut world = world_with(gpu);
    let handle = world
        .resource_mut::<RenderTextureRegistry>()
        .create(8, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let texture = texture_ref_from_parts(TextureRefParts::Render(handle.value()));

    let first = resolve(&mut world, texture).unwrap();
    assert_eq!(resolve(&mut world, texture), Ok(first));
    let size = world.resource::<TextureStore>().size(first).unwrap();
    assert_eq!((size.width, size.height), (8, 4));
}

#[test]
fn a_render_texture_asset_resolves_to_the_one_target_its_id_draws_into() {
    let Fixture { gpu, raw: _raw } = Fixture::with_resources();
    let mut world = world_with(gpu);
    let id = AssetId::new();
    let _asset = world
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTextureAsset>(id, &render_texture_asset(16, 8));
    let texture = TextureRef::from(AssetRef::<RenderTextureAsset>::new(id));

    let first = resolve(&mut world, texture).unwrap();
    assert_eq!(resolve(&mut world, texture), Ok(first));
    let size = world.resource::<TextureStore>().size(first).unwrap();
    assert_eq!((size.width, size.height), (16, 8));
}

#[test]
fn a_destroyed_or_never_issued_handle_is_stale() {
    let Fixture { gpu, raw: _raw } = Fixture::with_resources();
    let mut world = world_with(gpu);
    let render = world
        .resource_mut::<RenderTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    assert!(world.resource_mut::<RenderTextureRegistry>().destroy(render));
    let runtime = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert!(world.resource_mut::<RuntimeTextureRegistry>().destroy(runtime));

    for parts in [
        TextureRefParts::Render(render.value()),
        TextureRefParts::Runtime(runtime.value()),
        TextureRefParts::Render(0),
        TextureRefParts::Runtime(0),
    ] {
        let texture = texture_ref_from_parts(parts);
        assert_eq!(
            resolve(&mut world, texture),
            Err(TextureResolveError::StaleHandle(texture)),
            "{parts:?}"
        );
    }

    let replacement_render = world
        .resource_mut::<RenderTextureRegistry>()
        .create(8, 8, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let replacement_runtime = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert_ne!(render, replacement_render);
    assert_ne!(runtime, replacement_runtime);

    let stale_render = texture_ref_from_parts(TextureRefParts::Render(render.value()));
    let stale_runtime = texture_ref_from_parts(TextureRefParts::Runtime(runtime.value()));
    assert_eq!(
        resolve(&mut world, stale_render),
        Err(TextureResolveError::StaleHandle(stale_render))
    );
    assert_eq!(
        resolve(&mut world, stale_runtime),
        Err(TextureResolveError::StaleHandle(stale_runtime))
    );
    assert!(
        resolve(
            &mut world,
            texture_ref_from_parts(TextureRefParts::Render(replacement_render.value()))
        )
        .is_ok()
    );
}

#[test]
fn an_asset_kind_needs_its_own_asset_type_and_a_finished_load() {
    let Fixture { gpu, raw: _raw } = sampling_device();
    let mut world = world_with(gpu);
    let image = AssetId::new();
    let target = AssetId::new();
    let broken = AssetId::new();
    let unknown = AssetId::new();
    let _handles = {
        let server = world.resource::<AssetServer>();
        (
            server.load_from_bytes::<Texture>(image, &atex()),
            server.load_from_bytes::<RenderTextureAsset>(target, &render_texture_asset(4, 4)),
            server.load_from_bytes::<Texture>(broken, b"no image"),
        )
    };

    let cases = [
        (
            TextureRefParts::Asset(unknown),
            TextureResolveError::UnknownAsset(unknown),
        ),
        (
            TextureRefParts::RenderAsset(unknown),
            TextureResolveError::UnknownAsset(unknown),
        ),
        (
            TextureRefParts::Asset(target),
            TextureResolveError::WrongAssetType {
                id: target,
                expected: Texture::TYPE_NAME,
            },
        ),
        (
            TextureRefParts::RenderAsset(image),
            TextureResolveError::WrongAssetType {
                id: image,
                expected: RenderTextureAsset::TYPE_NAME,
            },
        ),
        (
            TextureRefParts::Asset(broken),
            TextureResolveError::AssetNotLoaded {
                id: broken,
                state: AssetState::Failed,
            },
        ),
    ];
    for (parts, error) in cases {
        assert_eq!(
            resolve(&mut world, texture_ref_from_parts(parts)),
            Err(error),
            "{parts:?}"
        );
    }
}

#[test]
fn a_texture_asset_handle_needs_a_texture_in_the_catalog_or_the_server() {
    let server = asset_server();
    let image = AssetId::new();
    let target = AssetId::new();
    let unknown = AssetId::new();
    let loaded = server.load_from_bytes::<Texture>(image, &atex());
    let _target = server.load_from_bytes::<RenderTextureAsset>(target, &render_texture_asset(4, 4));

    assert_eq!(
        texture_asset_handle(&server, image).map(|handle| handle.id()),
        Ok(loaded.id())
    );
    assert_eq!(
        texture_asset_handle(&server, target).map(|handle| handle.id()),
        Err(TextureResolveError::WrongAssetType {
            id: target,
            expected: Texture::TYPE_NAME,
        })
    );
    assert_eq!(
        texture_asset_handle(&server, unknown).map(|handle| handle.id()),
        Err(TextureResolveError::UnknownAsset(unknown))
    );
}

#[test]
fn an_image_the_device_cannot_sample_is_refused_before_any_upload() {
    let Fixture { gpu, raw: _raw } = Fixture::with_resources();
    let mut world = world_with(gpu);
    let id = AssetId::new();
    let _image = world.resource::<AssetServer>().load_from_bytes::<Texture>(id, &atex());

    assert_eq!(
        resolve(&mut world, TextureRef::from(AssetRef::<Texture>::new(id))),
        Err(TextureResolveError::UnsampleableImage(id))
    );
}

#[test]
fn each_missing_resource_is_named() {
    let id = AssetId::new();
    let asset = TextureRef::from(AssetRef::<Texture>::new(id));
    assert_eq!(
        resolve(&mut World::new(), asset),
        Err(TextureResolveError::MissingResource("AssetServer"))
    );

    let mut world = World::new();
    world.insert_resource(asset_server());
    let _image = world.resource::<AssetServer>().load_from_bytes::<Texture>(id, &atex());
    assert_eq!(
        resolve(&mut world, asset),
        Err(TextureResolveError::MissingResource("TextureStore"))
    );
    world.insert_resource(TextureStore::new());
    assert_eq!(
        resolve(&mut world, asset),
        Err(TextureResolveError::MissingResource("GpuDevice"))
    );

    let Fixture { gpu, raw: _raw } = Fixture::with_resources();
    world.insert_resource(gpu);
    let render = texture_ref_from_parts(TextureRefParts::Render(1 << 32));
    let runtime = texture_ref_from_parts(TextureRefParts::Runtime(1 << 32));
    assert_eq!(
        resolve(&mut world, render),
        Err(TextureResolveError::MissingResource("RenderTextureRegistry"))
    );
    assert_eq!(
        resolve(&mut world, runtime),
        Err(TextureResolveError::MissingResource("RuntimeTextureRegistry"))
    );
    let target = AssetId::new();
    let _target = world
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTextureAsset>(target, &render_texture_asset(4, 4));
    assert_eq!(
        resolve(
            &mut world,
            TextureRef::from(AssetRef::<RenderTextureAsset>::new(target))
        ),
        Err(TextureResolveError::MissingResource("RenderTextureRegistry"))
    );
}

#[test]
fn an_imported_texture_uploads_a_new_texture_in_the_requested_color_space() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = world_with(gpu);
    let id = AssetId::new();
    let _image = world.resource::<AssetServer>().load_from_bytes::<Texture>(id, &atex());
    let texture = TextureRef::from(AssetRef::<Texture>::new(id));

    let srgb = resolve_sampled(&mut world, texture, TextureColorSpace::Srgb).unwrap();
    let linear = resolve_sampled(&mut world, texture, TextureColorSpace::Linear).unwrap();
    assert_ne!(srgb, linear);
    let textures = world.resource::<TextureStore>();
    assert_eq!(
        textures.format(srgb).unwrap(),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(textures.format(linear).unwrap(), acacia_rhi::TextureFormat::Rgba8Unorm);
    let size = textures.size(srgb).unwrap();
    assert_eq!((size.width, size.height), (2, 2));
}

#[test]
fn a_runtime_texture_resolves_to_its_registry_texture_every_time() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = world_with(gpu);
    let handle = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    let texture = texture_ref_from_parts(TextureRefParts::Runtime(handle.value()));

    let first = resolve(&mut world, texture).unwrap();
    assert_eq!(resolve(&mut world, texture), Ok(first));
    let size = world.resource::<TextureStore>().size(first).unwrap();
    assert_eq!((size.width, size.height), (2, 2));
}
