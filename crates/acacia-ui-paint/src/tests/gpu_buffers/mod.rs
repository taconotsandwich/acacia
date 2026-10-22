use super::*;

#[test]
fn view_matrix_key_tracks_bitwise_matrix_changes() {
    let first = orthographic_2d(800.0, 600.0);
    let same = orthographic_2d(800.0, 600.0);
    let resized = orthographic_2d(1024.0, 600.0);

    assert_eq!(view_matrix_key(&first), view_matrix_key(&same));
    assert_ne!(view_matrix_key(&first), view_matrix_key(&resized));
}

#[test]
fn cache_bytes_changed_skips_identical_payloads() {
    let mut cache = Vec::new();
    assert!(cache_bytes_changed(&mut cache, &[1, 2, 3]));
    assert!(!cache_bytes_changed(&mut cache, &[1, 2, 3]));
    assert!(cache_bytes_changed(&mut cache, &[1, 2, 4]));
    assert_eq!(cache, vec![1, 2, 4]);
}

/// The bytes supplied to WGSL carry padded matrix columns and all four
/// fields without overwriting one another.
#[test]
fn planar_color_bytes_match_the_shader_uniform_layout() {
    let uniform = super::planar::color_uniform(crate::UiDynamicPlanarFrame {
        y: &[],
        u: &[],
        v: &[],
        y_stride: 0,
        uv_stride: 0,
        yuv_conversion_matrix: [11.0; 16],
        gamut_conversion_matrix: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0],
        src_transfer_function: [12.0; 4],
        sample_transform: [13.0; 6],
    });
    assert_eq!(&uniform[..16], &[11.0; 16]);
    assert_eq!(
        &uniform[16..28],
        &[1.0, 2.0, 3.0, 0.0, 4.0, 5.0, 6.0, 0.0, 7.0, 8.0, 9.0, 0.0]
    );
    assert_eq!(&uniform[28..32], &[12.0; 4]);
    assert_eq!(&uniform[32..38], &[13.0; 6]);
    assert_eq!(&uniform[38..], &[0.0; 2]);
    assert_eq!(std::mem::size_of_val(&uniform), 160);
}

/// A pass that writes a view slot leaves its own matrix there, so the cache
/// forgets what an upload put in the slot: a canvas given the slot next, such
/// as one in a window opened since, has its view written rather than skipped.
#[test]
fn a_view_slot_a_pass_wrote_is_uploaded_again() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = UiGpuBuffers::new();
    let frame = buffers.frames.current_mut();
    frame.view_stride = 256;
    frame.view_capacity = 2;
    frame.view_buffer = Some(
        gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
            label: Some("ui view slots"),
            size: 512,
            usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
        })
        .unwrap(),
    );
    let cached = |buffers: &UiGpuBuffers| {
        let cache = buffers.frame().upload_cache.lock().unwrap();
        cache.view_matrices.get(&1).copied()
    };
    let window = orthographic_2d(520.0, 620.0);
    buffers.upload_view_matrix_at(&gpu, 1, &window).unwrap();
    assert_eq!(cached(&buffers), Some(view_matrix_key(&window)));

    let mut encoder = gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
        label: Some("ui view slots"),
    });
    {
        let mut pass = encoder.begin_render_pass(&acacia_gpu::api::RenderPassDescriptor::default());
        buffers.record_view_matrix_at(&mut pass, 1, &orthographic_2d(1320.0, 860.0));
    }
    assert_eq!(cached(&buffers), None);
}

/// A texture source is sampled through the image shader, so only a frame that
/// decodes as an image does, at the size it declares, gets near the device.
#[test]
fn a_texture_frame_is_admitted_only_as_srgb_color_at_its_declared_size() {
    use crate::{UiDynamicFrame, UiDynamicFramePayload, UiDynamicImageSources};
    use crate::{UiDynamicSourceFormat, UiDynamicSourceRefusal, UiDynamicTextureFrame};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let texture = UiDynamicSourceId::new(
        acacia_window::WindowId(1),
        acacia_ui_api::UiElementId::new(0, 1),
    );
    let packed = UiDynamicSourceId::new(
        acacia_window::WindowId(1),
        acacia_ui_api::UiElementId::new(1, 1),
    );
    let mut sources = UiDynamicImageSources::new();
    sources.register(texture, UiDynamicSourceFormat::Texture);
    sources.register(packed, UiDynamicSourceFormat::Rgba8);
    let admit = |source, format, declared: [u32; 2]| {
        let (mut producer, consumer) = acacia_gpu::texture_exchange(
            &gpu,
            acacia_gpu::TextureExchangeDescriptor {
                label: "ui texture admission",
                format,
                usage: acacia_gpu::TextureUsages::RENDER_ATTACHMENT,
                slots: 2,
            },
        );
        let slot = producer.acquire(4, 2).unwrap().expect("a spare slot");
        producer.publish(slot);
        let frame = consumer.latest().expect("the published frame");
        sources.admit(
            source,
            &UiDynamicFrame {
                width: declared[0],
                height: declared[1],
                revision: frame.generation,
                payload: UiDynamicFramePayload::Texture(UiDynamicTextureFrame {
                    frame: &frame,
                    consumer: &consumer,
                }),
            },
        )
    };

    for format in [
        acacia_gpu::TextureFormat::Rgba8UnormSrgb,
        acacia_gpu::TextureFormat::Bgra8UnormSrgb,
    ] {
        assert_eq!(
            admit(texture, format, [4, 2]).ok(),
            Some(UiDynamicSourceFormat::Texture),
            "{format:?}"
        );
    }
    for format in [
        acacia_gpu::TextureFormat::Rgba8Unorm,
        acacia_gpu::TextureFormat::Rgba16Float,
    ] {
        assert!(
            matches!(
                admit(texture, format, [4, 2]),
                Err(UiDynamicSourceRefusal::UnsupportedFormat(found)) if found == format
            ),
            "{format:?}"
        );
    }
    assert!(matches!(
        admit(texture, acacia_gpu::TextureFormat::Rgba8UnormSrgb, [4, 4]),
        Err(UiDynamicSourceRefusal::SizeMismatch {
            declared: [4, 4],
            found: [4, 2],
        })
    ));
    assert!(matches!(
        admit(packed, acacia_gpu::TextureFormat::Rgba8UnormSrgb, [4, 2]),
        Err(UiDynamicSourceRefusal::FormatMismatch)
    ));
}
