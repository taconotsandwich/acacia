use acacia_rhi::{TextureDescriptor, TextureFormat};

use super::*;
use crate::timestamp_test_support::Fixture;

fn texture(textures: &mut TextureStore, gpu: &GpuDevice, height: u32, usage: TextureUsages) -> GpuTextureId {
    textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 4,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            usage,
        ),
    )
}

/// The scene colour must match the viewport in height as well as width.
/// The source also cannot be copied from, so a size check that let it
/// through would refuse it for its usage instead.
#[test]
fn a_scene_color_as_wide_as_the_viewport_but_taller_is_refused_for_its_size() {
    let Fixture { gpu, raw: _raw } = Fixture::with_resources();
    let mut textures = TextureStore::new();
    let source = texture(&mut textures, &gpu, 4, TextureUsages::RENDER_ATTACHMENT);
    let target = texture(&mut textures, &gpu, 4, TextureUsages::COPY_DST);
    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(textures);
    let viewport = CameraViewportPixels {
        x: 0,
        y: 0,
        width: 4,
        height: 2,
    };

    let error = copy_scene(&world, source, target, viewport).unwrap_err();
    assert!(matches!(error, CaptureError::ViewportMismatch));
    assert_eq!(
        error.to_string(),
        "scene color must cover exactly the capture viewport"
    );
}
