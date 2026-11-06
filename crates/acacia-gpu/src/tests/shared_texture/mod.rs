use acacia_rhi::{BackendId, RhiError};

use crate::api::{
    Color, CommandEncoderDescriptor, Extent3d, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, Texture, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDescriptor,
};
use crate::test_helpers::{gpu_test_graphics_config, try_init_gpu, validate_gpu_test_adapter};
use crate::{GpuDevice, GpuError, read_texture_rgba8};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 32;

fn frame() -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: Some("shared frame"),
        size: Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        view_formats: &[],
    }
}

fn clear(gpu: &GpuDevice, texture: &Texture, color: Color) {
    let view = texture.create_view(&TextureViewDescriptor::default());
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("shared texture clear"),
    });
    {
        let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("shared texture clear"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(color),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }
    gpu.submit(encoder.finish()).expect("submit the clear");
    gpu.poll_wait().expect("the clear completes");
}

fn pixels(gpu: &GpuDevice, texture: &Texture) -> Vec<u8> {
    pollster::block_on(read_texture_rgba8(gpu, texture, WIDTH, HEIGHT))
}

fn filled(rgba: [u8; 4]) -> Vec<u8> {
    rgba.repeat((WIDTH * HEIGHT) as usize)
}

#[test]
fn pixels_one_device_draws_into_shared_memory_are_read_by_another() {
    let Some(drawing) = try_init_gpu() else {
        return;
    };
    let showing = GpuDevice::new_with_config(&gpu_test_graphics_config())
        .and_then(validate_gpu_test_adapter)
        .expect("a second device on the test adapter");
    let (shown, memory) = match showing.create_shared_texture(&frame()) {
        Err(GpuError::Rhi(RhiError::Unsupported { .. }))
            if showing.backend().id != BackendId::VULKAN
                && showing.backend().id != BackendId::METAL =>
        {
            return;
        }
        result => result.expect("the native backends share textures"),
    };
    let drawn = drawing
        .import_shared_texture(&frame(), memory)
        .expect("the same adapter imports the memory");

    clear(
        &drawing,
        &drawn,
        Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        },
    );
    assert_eq!(pixels(&showing, &shown), filled([255, 0, 0, 255]));

    clear(
        &showing,
        &shown,
        Color {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        },
    );
    assert_eq!(pixels(&drawing, &drawn), filled([0, 0, 255, 255]));
}

#[test]
fn memory_is_imported_only_for_the_descriptor_it_was_exported_with() {
    let Some(drawing) = try_init_gpu() else {
        return;
    };
    let Ok((_shown, memory)) = drawing.create_shared_texture(&frame()) else {
        return;
    };
    let wider = TextureDescriptor {
        size: Extent3d {
            width: WIDTH * 2,
            ..frame().size
        },
        ..frame()
    };
    assert!(matches!(
        drawing.import_shared_texture(&wider, memory),
        Err(GpuError::Rhi(RhiError::InvalidDescriptor { .. }))
    ));
}
