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
    world.insert_resource(RuntimeRenderTextureRegistry::new());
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
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(8, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(handle.value()));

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
        .load_from_bytes::<RenderTexture>(id, &render_texture_asset(16, 8));
    let texture = TextureRef::from(AssetRef::<RenderTexture>::new(id));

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
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    assert!(world.resource_mut::<RuntimeRenderTextureRegistry>().destroy(render));
    let runtime = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert!(world.resource_mut::<RuntimeTextureRegistry>().destroy(runtime));

    for parts in [
        TextureRefParts::RuntimeRenderTexture(render.value()),
        TextureRefParts::RuntimeTexture(runtime.value()),
        TextureRefParts::RuntimeRenderTexture(0),
        TextureRefParts::RuntimeTexture(0),
    ] {
        let texture = texture_ref_from_parts(parts);
        assert_eq!(
            resolve(&mut world, texture),
            Err(TextureResolveError::StaleHandle(texture)),
            "{parts:?}"
        );
    }

    let replacement_render = world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(8, 8, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let replacement_runtime = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert_ne!(render, replacement_render);
    assert_ne!(runtime, replacement_runtime);

    let stale_render = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(render.value()));
    let stale_runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(runtime.value()));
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
            texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(replacement_render.value()))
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
            server.load_from_bytes::<RenderTexture>(target, &render_texture_asset(4, 4)),
            server.load_from_bytes::<Texture>(broken, b"no image"),
        )
    };

    let cases = [
        (
            TextureRefParts::Texture(unknown),
            TextureResolveError::UnknownAsset(unknown),
        ),
        (
            TextureRefParts::RenderTexture(unknown),
            TextureResolveError::UnknownAsset(unknown),
        ),
        (
            TextureRefParts::Texture(target),
            TextureResolveError::WrongAssetType {
                id: target,
                expected: Texture::TYPE_NAME,
            },
        ),
        (
            TextureRefParts::RenderTexture(image),
            TextureResolveError::WrongAssetType {
                id: image,
                expected: RenderTexture::TYPE_NAME,
            },
        ),
        (
            TextureRefParts::Texture(broken),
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
    let _target = server.load_from_bytes::<RenderTexture>(target, &render_texture_asset(4, 4));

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
    let render = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(1 << 32));
    let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(1 << 32));
    assert_eq!(
        resolve(&mut world, render),
        Err(TextureResolveError::MissingResource("RuntimeRenderTextureRegistry"))
    );
    assert_eq!(
        resolve(&mut world, runtime),
        Err(TextureResolveError::MissingResource("RuntimeTextureRegistry"))
    );
    let target = AssetId::new();
    let _target = world
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTexture>(target, &render_texture_asset(4, 4));
    assert_eq!(
        resolve(&mut world, TextureRef::from(AssetRef::<RenderTexture>::new(target))),
        Err(TextureResolveError::MissingResource("RuntimeRenderTextureRegistry"))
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

/// An ATEX texture of `width` by `height` in `format`, carrying `data` as mip 0.
fn atex_with(width: u32, height: u32, format: ImageFormat, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&format.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
}

#[test]
fn resolve_rgba8_pixels_reads_an_imported_texture_asset() {
    let mut world = World::new();
    world.insert_resource(asset_server());
    let pixels: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let id = AssetId::new();
    let _handle = world
        .resource::<AssetServer>()
        .load_from_bytes::<Texture>(id, &atex_with(2, 2, ImageFormat::Rgba8, &pixels));
    let texture = TextureRef::from(AssetRef::<Texture>::new(id));

    let resolved = resolve_rgba8_pixels(&world, texture, 256).unwrap();
    assert_eq!((resolved.width, resolved.height), (2, 2));
    assert_eq!(&*resolved.rgba, &pixels);
    let exact = resolve_rgba8_pixels(&world, texture, 2).unwrap();
    assert_eq!((exact.width, exact.height), (2, 2));
    assert_eq!(&*exact.rgba, &pixels);
}

#[test]
fn resolve_rgba8_pixels_reads_both_rgba8_runtime_texture_formats() {
    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        let mut world = World::new();
        let mut registry = RuntimeTextureRegistry::new();
        let handle = registry.create(3, 2, format, &GraphicsLimits::default()).unwrap();
        let pixels: Vec<u8> = (0..(3 * 2 * 4) as u8).collect();
        registry.set_pixels(handle, &pixels).unwrap();
        world.insert_resource(registry);

        let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()));
        let resolved = resolve_rgba8_pixels(&world, texture, 256).unwrap();
        assert_eq!((resolved.width, resolved.height), (3, 2), "{format:?}");
        assert_eq!(&*resolved.rgba, pixels.as_slice(), "{format:?}");
    }
}

#[test]
fn resolve_rgba8_pixels_refuses_nil_and_render_kinds() {
    let world = World::new();
    assert_eq!(
        resolve_rgba8_pixels(&world, TextureRef::nil(), 256),
        Err(TextureResolveError::Nil)
    );

    let render = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(1 << 32));
    let render_asset = TextureRef::from(AssetRef::<RenderTexture>::new(AssetId::new()));
    assert_eq!(
        resolve_rgba8_pixels(&world, render, 256),
        Err(TextureResolveError::NoCpuPixels(render))
    );
    assert_eq!(
        resolve_rgba8_pixels(&world, render_asset, 256),
        Err(TextureResolveError::NoCpuPixels(render_asset))
    );
}

#[test]
fn resolve_rgba8_pixels_reports_missing_resources_and_asset_errors() {
    let id = AssetId::new();
    let asset = TextureRef::from(AssetRef::<Texture>::new(id));
    let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(1 << 32));
    assert_eq!(
        resolve_rgba8_pixels(&World::new(), asset, 256),
        Err(TextureResolveError::MissingResource("AssetServer"))
    );
    assert_eq!(
        resolve_rgba8_pixels(&World::new(), runtime, 256),
        Err(TextureResolveError::MissingResource("RuntimeTextureRegistry"))
    );

    let mut world = World::new();
    world.insert_resource(asset_server());
    let wrong_id = AssetId::new();
    let broken_id = AssetId::new();
    let unknown_id = AssetId::new();
    let _handles = {
        let server = world.resource::<AssetServer>();
        (
            server.load_from_bytes::<RenderTexture>(wrong_id, &render_texture_asset(4, 4)),
            server.load_from_bytes::<Texture>(broken_id, b"not an image"),
        )
    };

    assert_eq!(
        resolve_rgba8_pixels(&world, TextureRef::from(AssetRef::<Texture>::new(unknown_id)), 256),
        Err(TextureResolveError::UnknownAsset(unknown_id))
    );
    assert_eq!(
        resolve_rgba8_pixels(&world, TextureRef::from(AssetRef::<Texture>::new(wrong_id)), 256),
        Err(TextureResolveError::WrongAssetType {
            id: wrong_id,
            expected: Texture::TYPE_NAME,
        })
    );
    assert_eq!(
        resolve_rgba8_pixels(&world, TextureRef::from(AssetRef::<Texture>::new(broken_id)), 256),
        Err(TextureResolveError::AssetNotLoaded {
            id: broken_id,
            state: AssetState::Failed,
        })
    );
}

#[test]
fn resolve_rgba8_pixels_refuses_stale_format_size_and_incomplete_data() {
    let mut world = World::new();
    world.insert_resource(asset_server());
    let mut registry = RuntimeTextureRegistry::new();

    let dead = registry
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    assert!(registry.destroy(dead));
    let r8 = registry
        .create(2, 2, TextureFormat::R8Unorm, &GraphicsLimits::default())
        .unwrap();
    let f16 = registry
        .create(2, 2, TextureFormat::Rgba16Float, &GraphicsLimits::default())
        .unwrap();
    let wide = registry
        .create(257, 1, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    let tall = registry
        .create(1, 257, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    let truncated = registry
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    acacia_gpu::engine::RuntimeTextureState::of_mut(registry.get_mut(truncated).unwrap())
        .cpu_buffer
        .truncate(4);
    let zero_wide = registry
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    registry.get_mut(zero_wide).unwrap().width = 0;
    let zero_tall = registry
        .create(2, 2, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();
    registry.get_mut(zero_tall).unwrap().height = 0;
    world.insert_resource(registry);

    for stale in [
        texture_ref_from_parts(TextureRefParts::RuntimeTexture(dead.value())),
        texture_ref_from_parts(TextureRefParts::RuntimeTexture(0)),
    ] {
        assert_eq!(
            resolve_rgba8_pixels(&world, stale, 256),
            Err(TextureResolveError::StaleHandle(stale))
        );
    }

    for bad_format in [r8, f16] {
        let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(bad_format.value()));
        assert_eq!(
            resolve_rgba8_pixels(&world, texture, 256),
            Err(TextureResolveError::UnsupportedPixelFormat(texture))
        );
    }

    let wide_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(wide.value()));
    assert_eq!(
        resolve_rgba8_pixels(&world, wide_ref, 256),
        Err(TextureResolveError::DimensionsOutOfRange {
            texture: wide_ref,
            width: 257,
            height: 1,
            max_side: 256,
        })
    );
    let tall_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(tall.value()));
    assert_eq!(
        resolve_rgba8_pixels(&world, tall_ref, 256),
        Err(TextureResolveError::DimensionsOutOfRange {
            texture: tall_ref,
            width: 1,
            height: 257,
            max_side: 256,
        })
    );
    let truncated_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(truncated.value()));
    assert_eq!(
        resolve_rgba8_pixels(&world, truncated_ref, 256),
        Err(TextureResolveError::IncompletePixelData(truncated_ref))
    );
    let zero_wide_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(zero_wide.value()));
    assert_eq!(
        resolve_rgba8_pixels(&world, zero_wide_ref, 256),
        Err(TextureResolveError::DimensionsOutOfRange {
            texture: zero_wide_ref,
            width: 0,
            height: 2,
            max_side: 256,
        })
    );
    let zero_tall_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(zero_tall.value()));
    assert_eq!(
        resolve_rgba8_pixels(&world, zero_tall_ref, 256),
        Err(TextureResolveError::DimensionsOutOfRange {
            texture: zero_tall_ref,
            width: 2,
            height: 0,
            max_side: 256,
        })
    );

    let bc7_id = AssetId::new();
    let wide_asset_id = AssetId::new();
    let tall_asset_id = AssetId::new();
    let _handles = {
        let server = world.resource::<AssetServer>();
        (
            server.load_from_bytes::<Texture>(bc7_id, &atex_with(4, 4, ImageFormat::Bc7, &[0; 16])),
            server.load_from_bytes::<Texture>(wide_asset_id, &atex_with(257, 1, ImageFormat::Rgba8, &[255; 257 * 4])),
            server.load_from_bytes::<Texture>(tall_asset_id, &atex_with(1, 257, ImageFormat::Rgba8, &[255; 257 * 4])),
        )
    };
    let bc7_ref = TextureRef::from(AssetRef::<Texture>::new(bc7_id));
    let wide_asset_ref = TextureRef::from(AssetRef::<Texture>::new(wide_asset_id));
    let tall_asset_ref = TextureRef::from(AssetRef::<Texture>::new(tall_asset_id));
    assert_eq!(
        resolve_rgba8_pixels(&world, bc7_ref, 256),
        Err(TextureResolveError::UnsupportedPixelFormat(bc7_ref))
    );
    assert_eq!(
        resolve_rgba8_pixels(&world, wide_asset_ref, 256),
        Err(TextureResolveError::DimensionsOutOfRange {
            texture: wide_asset_ref,
            width: 257,
            height: 1,
            max_side: 256,
        })
    );
    assert_eq!(
        resolve_rgba8_pixels(&world, tall_asset_ref, 256),
        Err(TextureResolveError::DimensionsOutOfRange {
            texture: tall_asset_ref,
            width: 1,
            height: 257,
            max_side: 256,
        })
    );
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
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()));

    let first = resolve(&mut world, texture).unwrap();
    assert_eq!(resolve(&mut world, texture), Ok(first));
    let size = world.resource::<TextureStore>().size(first).unwrap();
    assert_eq!((size.width, size.height), (2, 2));
}
