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
    let uniform = super::planar::color_uniform(crate::UIDynamicPlanarFrame {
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
fn dynamic_and_yuv_buffer_decisions_hold_without_a_device() {
    use super::dynamic::{rgba8_entry_is_current, rgba8_entry_needs_recreate, texture_entry_is_current};
    use super::planar::{
        YuvSourceKind, color_uniform_buffer_descriptor, extract_sample_transform, nv12_entry_is_reusable,
        nv12_update_action, planar_entry_needs_recreate,
    };

    assert!(rgba8_entry_is_current(Some(4), false, false, [8, 6], 4, [8, 6]));
    assert!(!rgba8_entry_is_current(Some(3), false, false, [8, 6], 4, [8, 6]));
    assert!(!rgba8_entry_is_current(Some(4), true, false, [8, 6], 4, [8, 6]));
    assert!(!rgba8_entry_is_current(Some(4), false, true, [8, 6], 4, [8, 6]));
    assert!(!rgba8_entry_is_current(Some(4), false, false, [8, 4], 4, [8, 6]));

    assert!(!rgba8_entry_needs_recreate(false, false, [8, 6], [8, 6]));
    assert!(rgba8_entry_needs_recreate(true, false, [8, 6], [8, 6]));
    assert!(rgba8_entry_needs_recreate(false, true, [8, 6], [8, 6]));
    assert!(rgba8_entry_needs_recreate(false, false, [4, 6], [8, 6]));

    assert!(texture_entry_is_current(Some(5), false, true, 5));
    assert!(!texture_entry_is_current(Some(4), false, true, 5));
    assert!(!texture_entry_is_current(Some(5), true, true, 5));
    assert!(!texture_entry_is_current(Some(5), false, false, 5));

    assert!(!planar_entry_needs_recreate(Some(YuvSourceKind::Planar), [4, 4], 4, 4));
    assert!(planar_entry_needs_recreate(Some(YuvSourceKind::Nv12), [4, 4], 4, 4));
    assert!(planar_entry_needs_recreate(None, [4, 4], 4, 4));
    assert!(planar_entry_needs_recreate(Some(YuvSourceKind::Planar), [8, 4], 4, 4));

    assert!(nv12_entry_is_reusable(Some(YuvSourceKind::Nv12), true));
    assert!(!nv12_entry_is_reusable(Some(YuvSourceKind::Planar), true));
    assert!(!nv12_entry_is_reusable(Some(YuvSourceKind::Nv12), false));

    assert_eq!(nv12_update_action(true, true), (false, false));
    assert_eq!(nv12_update_action(true, false), (true, false));
    assert_eq!(nv12_update_action(false, true), (false, true));
    assert_eq!(nv12_update_action(false, false), (true, true));

    let mut uniform = [0.0_f32; 40];
    uniform[32..38].copy_from_slice(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    assert_eq!(extract_sample_transform(None), None);
    assert_eq!(
        extract_sample_transform(Some(uniform)),
        Some([1.0, 2.0, 3.0, 4.0, 5.0, 6.0])
    );

    let desc = color_uniform_buffer_descriptor("ui_nv12_color");
    assert_eq!(desc.size, 160);
    assert_eq!(
        desc.usage,
        acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST
    );
}

#[test]
fn a_view_slot_a_pass_wrote_is_uploaded_again() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = UIGpuBuffers::new();
    let frame = buffers.frames.current_mut();
    frame.view_stride = 256;
    frame.view_capacity = 2;
    frame.view_buffer = Some(
        gpu.create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            "ui view slots",
            512,
            acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
        ))
        .unwrap(),
    );
    let cached = |buffers: &UIGpuBuffers| {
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
    use crate::{UIDynamicFrame, UIDynamicFramePayload, UIDynamicImageSources};
    use crate::{UIDynamicSourceError, UIDynamicSourceFormat, UIDynamicTextureFrame};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let texture = UIDynamicSourceId::new(acacia_window::WindowId(1), acacia_ui_api::UIElementId::new(0, 1));
    let packed = UIDynamicSourceId::new(acacia_window::WindowId(1), acacia_ui_api::UIElementId::new(1, 1));
    let mut sources = UIDynamicImageSources::new();
    sources.register(texture, UIDynamicSourceFormat::Texture);
    sources.register(packed, UIDynamicSourceFormat::Rgba8);
    let admit = |source, format, declared: [u32; 2]| {
        let (mut producer, consumer) = acacia_gpu::texture_exchange(
            &gpu,
            acacia_gpu::TextureExchangeDescriptor {
                label: "ui texture admission",
                format,
                usage: acacia_rhi::TextureUsages::RENDER_ATTACHMENT,
                slots: 2,
            },
        );
        let slot = producer.acquire(4, 2).unwrap().expect("a spare slot");
        producer.publish(slot);
        let frame = consumer.latest().expect("the published frame");
        sources.admit(
            source,
            &UIDynamicFrame {
                width: declared[0],
                height: declared[1],
                revision: frame.generation,
                payload: UIDynamicFramePayload::Texture(UIDynamicTextureFrame {
                    frame: &frame,
                    consumer: &consumer,
                }),
            },
        )
    };

    for format in [
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        acacia_rhi::TextureFormat::Bgra8UnormSrgb,
    ] {
        assert_eq!(
            admit(texture, format, [4, 2]).ok(),
            Some(UIDynamicSourceFormat::Texture),
            "{format:?}"
        );
    }
    for format in [
        acacia_rhi::TextureFormat::Rgba8Unorm,
        acacia_rhi::TextureFormat::Rgba16Float,
    ] {
        assert!(
            matches!(
                admit(texture, format, [4, 2]),
                Err(UIDynamicSourceError::UnsupportedFormat(found)) if found == format
            ),
            "{format:?}"
        );
    }
    assert!(matches!(
        admit(texture, acacia_rhi::TextureFormat::Rgba8UnormSrgb, [4, 4]),
        Err(UIDynamicSourceError::SizeMismatch {
            declared: [4, 4],
            found: [4, 2],
        })
    ));
    assert!(matches!(
        admit(packed, acacia_rhi::TextureFormat::Rgba8UnormSrgb, [4, 2]),
        Err(UIDynamicSourceError::FormatMismatch)
    ));
}

#[test]
fn nv12_admission_uses_the_plane_views_when_the_device_has_no_multiplanar_format() {
    use crate::{
        UIDynamicFrame, UIDynamicFramePayload, UIDynamicImageSources, UIDynamicNv12Frame, UIDynamicSourceFormat,
    };
    use acacia_gpu::{ExchangeView, TextureExchangeDescriptor, texture_exchange};
    use acacia_rhi::{TextureFormat, TextureUsages, TextureViewDescriptor};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let plane = |format, width, height| {
        let (mut producer, consumer) = texture_exchange(
            &gpu,
            TextureExchangeDescriptor {
                label: "video plane",
                format,
                usage: TextureUsages::COPY_SRC,
                slots: 2,
            },
        );
        let slot = producer.acquire(width, height).unwrap().unwrap();
        (producer.publish(slot), consumer)
    };
    let (mut frame, consumer) = plane(TextureFormat::R8Unorm, 4, 2);
    let (uv, _) = plane(TextureFormat::Rg8Unorm, 2, 1);
    frame.format = TextureFormat::Nv12;
    frame.view = ExchangeView::TwoPlane {
        luma: frame.texture.create_view(&TextureViewDescriptor::default()),
        chroma: uv.texture.create_view(&TextureViewDescriptor::default()),
    };
    let id = UIDynamicSourceId::new(acacia_window::WindowId(1), acacia_ui_api::UIElementId::new(2, 1));
    let mut sources = UIDynamicImageSources::new();
    sources.register(id, UIDynamicSourceFormat::Nv12);
    let offered = UIDynamicFrame {
        width: 4,
        height: 2,
        revision: 1,
        payload: UIDynamicFramePayload::Nv12(UIDynamicNv12Frame {
            frame: &frame,
            consumer: &consumer,
            yuv_conversion_matrix: [1.0; 16],
            gamut_conversion_matrix: [1.0; 9],
            src_transfer_function: [1.0; 4],
            sample_transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }),
    };
    assert_eq!(sources.admit(id, &offered).unwrap(), UIDynamicSourceFormat::Nv12);
}

#[test]
fn nv12_admission_accepts_two_plane_frames_and_texture_refuses_them() {
    use crate::{
        UIDynamicFrame, UIDynamicFramePayload, UIDynamicImageSources, UIDynamicNv12Frame, UIDynamicSourceError,
        UIDynamicSourceFormat, UIDynamicTextureFrame,
    };

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let Some(caps) = gpu.texture_format_capabilities(acacia_rhi::TextureFormat::Nv12) else {
        return;
    };
    if !caps.allowed_usages.contains(acacia_rhi::TextureUsages::TEXTURE_BINDING) {
        return;
    }

    let nv12_source = UIDynamicSourceId::new(acacia_window::WindowId(1), acacia_ui_api::UIElementId::new(2, 1));
    let texture_source = UIDynamicSourceId::new(acacia_window::WindowId(1), acacia_ui_api::UIElementId::new(3, 1));
    let mut sources = UIDynamicImageSources::new();
    sources.register(nv12_source, UIDynamicSourceFormat::Nv12);
    sources.register(texture_source, UIDynamicSourceFormat::Texture);

    let (mut nv12_producer, nv12_consumer) = acacia_gpu::texture_exchange(
        &gpu,
        acacia_gpu::TextureExchangeDescriptor {
            label: "ui nv12 admission",
            format: acacia_rhi::TextureFormat::Nv12,
            usage: acacia_rhi::TextureUsages::COPY_DST,
            slots: 2,
        },
    );
    let slot = nv12_producer.acquire(4, 2).unwrap().expect("a spare Nv12 slot");
    nv12_producer.publish(slot);
    let nv12_frame = nv12_consumer.latest().expect("published Nv12 frame");

    assert!(matches!(
        sources.admit(
            texture_source,
            &UIDynamicFrame {
                width: 4,
                height: 2,
                revision: 1,
                payload: UIDynamicFramePayload::Texture(UIDynamicTextureFrame {
                    frame: &nv12_frame,
                    consumer: &nv12_consumer,
                }),
            },
        ),
        Err(UIDynamicSourceError::UnsupportedFormat(acacia_rhi::TextureFormat::Nv12))
    ));

    let payload = |sample_transform| {
        UIDynamicFramePayload::Nv12(UIDynamicNv12Frame {
            frame: &nv12_frame,
            consumer: &nv12_consumer,
            yuv_conversion_matrix: [1.0; 16],
            gamut_conversion_matrix: [1.0; 9],
            src_transfer_function: [1.0; 4],
            sample_transform,
        })
    };
    assert_eq!(
        sources
            .admit(
                nv12_source,
                &UIDynamicFrame {
                    width: 4,
                    height: 2,
                    revision: 1,
                    payload: payload([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                },
            )
            .ok(),
        Some(UIDynamicSourceFormat::Nv12)
    );
    assert!(matches!(
        sources.admit(
            nv12_source,
            &UIDynamicFrame {
                width: 8,
                height: 2,
                revision: 1,
                payload: payload([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            },
        ),
        Err(UIDynamicSourceError::SizeMismatch {
            declared: [8, 2],
            found: [4, 2],
        })
    ));
    assert!(matches!(
        sources.admit(
            nv12_source,
            &UIDynamicFrame {
                width: 4,
                height: 2,
                revision: 1,
                payload: payload([f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]),
            },
        ),
        Err(UIDynamicSourceError::NonFiniteTransform)
    ));

    let (mut rgba_producer, rgba_consumer) = acacia_gpu::texture_exchange(
        &gpu,
        acacia_gpu::TextureExchangeDescriptor {
            label: "ui rgba admission for nv12 check",
            format: acacia_rhi::TextureFormat::Rgba8UnormSrgb,
            usage: acacia_rhi::TextureUsages::RENDER_ATTACHMENT,
            slots: 2,
        },
    );
    let slot = rgba_producer.acquire(4, 2).unwrap().expect("a spare RGBA slot");
    rgba_producer.publish(slot);
    let rgba_frame = rgba_consumer.latest().expect("published RGBA frame");
    assert!(matches!(
        sources.admit(
            nv12_source,
            &UIDynamicFrame {
                width: 4,
                height: 2,
                revision: 2,
                payload: UIDynamicFramePayload::Nv12(UIDynamicNv12Frame {
                    frame: &rgba_frame,
                    consumer: &rgba_consumer,
                    yuv_conversion_matrix: [1.0; 16],
                    gamut_conversion_matrix: [1.0; 9],
                    src_transfer_function: [1.0; 4],
                    sample_transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                }),
            },
        ),
        Err(UIDynamicSourceError::UnsupportedFormat(
            acacia_rhi::TextureFormat::Rgba8UnormSrgb
        ))
    ));
}

#[test]
fn sampled_texture_lend_protects_published_slot_from_reuse() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let (mut producer, consumer) = acacia_gpu::texture_exchange(
        &gpu,
        acacia_gpu::TextureExchangeDescriptor {
            label: "ui sampled lend test",
            format: acacia_rhi::TextureFormat::Rgba8UnormSrgb,
            usage: acacia_rhi::TextureUsages::COPY_DST,
            slots: 2,
        },
    );
    let first = producer.acquire(4, 2).unwrap().expect("first spare slot");
    let frame = producer.publish(first);
    assert!(ensure_exchange_device(&gpu, &frame).is_ok());

    let lent = SampledTexture::lend(&consumer, frame.generation);
    assert_eq!(lent.generation, frame.generation);
    // Publishing a second slot makes slot 0 no longer latest, yet still lent.
    let second = producer.acquire(4, 2).unwrap().expect("second spare slot");
    producer.publish(second);
    assert!(
        !producer.is_spare(0).unwrap(),
        "a slot lent via SampledTexture::lend stays protected until sampled"
    );
}
