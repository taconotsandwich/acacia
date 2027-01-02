use acacia_core::TextureColorSpace;
use acacia_core::engine::EntityBits;
use acacia_import_support::compression::{AtexBakeOptions, bake_atex_texture};
use acacia_ui_paint::{ResolvedUIImage, UIDrawList, UIImageResolveContext, UIImageResolvers, UIOverlayDrawList};

use super::{CanvasMode, SIZE, assert_pixel, configured_world, gallery, render_prepared};

fn image_id() -> acacia_core::AssetId {
    "00000000-0000-0000-0000-000000000001".parse().unwrap()
}

fn resolve(context: &mut UIImageResolveContext<'_>) -> Option<ResolvedUIImage> {
    let image = context.asset_server.load::<acacia_image::Texture>(image_id()).get()?;
    assert!(
        context.upload_texture(&image),
        "{}x{} {:?} must be uploadable",
        image.width(),
        image.height(),
        acacia_image::engine::texture_format(&image)
    );
    Some(ResolvedUIImage {
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        size_px: [image.width() as f32, image.height() as f32],
    })
}

#[test]
fn imported_small_images_render_at_their_authored_size_after_remounting() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for size in [13, 22, 26, 52] {
        // Keep the transparent region wider than a mip footprint when the
        // aligned 52px source is minified into the 32px image element.
        let border = (size / 8).max(2);
        let rgba: Vec<u8> = (0..size * size)
            .flat_map(|i| {
                let (x, y) = (i % size, i / size);
                let alpha = if x < border || y < border || x >= size - border || y >= size - border {
                    0
                } else {
                    255
                };
                if x < size / 2 {
                    [255, 0, 0, alpha]
                } else {
                    [0, 0, 255, alpha]
                }
            })
            .collect();
        let baked = bake_atex_texture(
            rgba,
            size,
            size,
            AtexBakeOptions {
                max_size: 64,
                generate_mips: true,
                format: acacia_asset::TextureFormatOverride::Bc,
                premultiply: false,
                input_space: TextureColorSpace::Srgb,
            },
        )
        .unwrap();
        let mut server = acacia_loader::AssetServer::new();
        server.register_loader(acacia_image::ImageLoader);
        let handle = server.load_from_bytes::<acacia_image::Texture>(image_id(), &baked.atex);
        let image = handle.get().expect("decode the imported ATEX");
        assert_eq!([image.width(), image.height()], [size; 2]);

        let mut fixture = gallery::authored("#image { left: 16px; top: 16px; }", "", false, SIZE);
        let list = fixture.remove_resource::<UIDrawList>().unwrap();
        let entries = fixture.remove_resource::<UIOverlayDrawList>().unwrap();
        let format = acacia_rhi::TextureFormat::Rgba8Unorm;
        let (mut world, feature) = configured_world(&gpu, list, format, CanvasMode::Overlay, |world| {
            world.insert_resource(entries);
            world.insert_resource(server);
            let mut resolvers = UIImageResolvers::new();
            resolvers.register(resolve);
            world.insert_resource(resolvers);
        });
        for generation in 1..=3 {
            world.resource_mut::<UIOverlayDrawList>().entries[0].entity = acacia_core::Entity::new(0, generation);
            acacia_ui_paint::ui_gpu_upload_system(&mut world);
            let pixels = render_prepared(&gpu, &world, feature.as_ref(), format, CanvasMode::Overlay, [SIZE; 2]);
            assert_pixel(&pixels, [24, 32], [255, 0, 0, 255], 4);
            assert_pixel(&pixels, [40, 32], [0, 0, 255, 255], 4);
            assert_pixel(&pixels, [16, 32], [0, 0, 0, 255], 4);
            assert_pixel(&pixels, [12, 32], [0, 0, 0, 255], 1);
        }
    }
}
