use super::{CanvasMode, SIZE, assert_pixel, configured_world, gallery, render_prepared};
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_rhi::TextureFormat;
use acacia_ui_api::UIImageSampler;
use acacia_ui_paint::*;
use std::sync::Mutex;

const OUTPUT: TextureFormat = TextureFormat::Rgba8Unorm;

/// A 4x2 frame: an opaque red row over a half-transparent green one, with the
/// green's alpha straight rather than premultiplied.
const FRAME: [u8; 32] = [
    255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 0, 255, 0, 128, 0, 255, 0, 128, 0, 255, 0, 128, 0,
    255, 0, 128,
];

struct Exchanged {
    consumer: acacia_gpu::TextureConsumer,
    refusals: Mutex<Vec<UIDynamicSourceError>>,
}
impl acacia_ecs::Resource for Exchanged {}

/// Offers the exchange's latest frame every frame, as a viewport would.
fn texture_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    let exchanged = world.resource::<Exchanged>();
    let Some(frame) = exchanged.consumer.latest() else {
        return;
    };
    for (source, _) in world.resource::<UIDynamicImageSources>().iter() {
        let offered = UIDynamicFrame {
            width: frame.width,
            height: frame.height,
            revision: frame.generation,
            payload: UIDynamicFramePayload::Texture(UIDynamicTextureFrame {
                frame: &frame,
                consumer: &exchanged.consumer,
            }),
        };
        if let Err(refusal) = sink.submit(source, offered) {
            exchanged.refusals.lock().unwrap().push(refusal);
        }
    }
}

fn pixels_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    for (source, _) in world.resource::<UIDynamicImageSources>().iter() {
        sink.submit(
            source,
            UIDynamicFrame {
                width: 4,
                height: 2,
                revision: 1,
                payload: UIDynamicFramePayload::Rgba8(&FRAME),
            },
        )
        .unwrap();
    }
}

fn exchange(gpu: &GpuDevice, format: TextureFormat) -> (acacia_gpu::TextureProducer, acacia_gpu::TextureConsumer) {
    acacia_gpu::texture_exchange(
        gpu,
        acacia_gpu::TextureExchangeDescriptor {
            label: "ui texture source test",
            format,
            usage: acacia_rhi::TextureUsages::COPY_DST,
            slots: 2,
        },
    )
}

/// Renders `pixels` into a spare slot the way a producer's render would land
/// there, and publishes it.
fn produce(gpu: &GpuDevice, producer: &mut acacia_gpu::TextureProducer, pixels: &[u8]) {
    let slot = producer.acquire(4, 2).unwrap().expect("a spare slot to produce into");
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: slot.texture(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        pixels,
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(16),
            rows_per_image: Some(2),
        },
        acacia_rhi::Extent3d {
            width: 4,
            height: 2,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    producer.publish(slot);
}

/// The gallery's authored image, shown from a dynamic source registered as
/// `format` and fed by `pump`.
fn world_with(
    gpu: &GpuDevice,
    format: UIDynamicSourceFormat,
    pump: UIDynamicFramePump,
    configure: impl FnOnce(&mut World),
) -> (World, Box<dyn AcaciaRenderFeature>, UIDynamicSourceId) {
    let mut authored = gallery::authored("", "", true, SIZE);
    let list = authored.remove_resource::<UIDrawList>().unwrap();
    let entries = authored.remove_resource::<UIOverlayDrawList>().unwrap();
    let source = list
        .batches
        .iter()
        .find_map(|batch| match batch.image_source {
            Some(UIImageSource::Dynamic(source)) => Some(source),
            _ => None,
        })
        .expect("the authored image is a dynamic source");
    let (world, feature) = configured_world(gpu, list, OUTPUT, CanvasMode::Overlay, |world| {
        world.insert_resource(entries);
        world.insert_resource(acacia_loader::AssetServer::new());
        let mut sources = UIDynamicImageSources::new();
        sources.register(source, format);
        world.insert_resource(sources);
        let mut pumps = UIDynamicFramePumps::new();
        pumps.register(pump);
        world.insert_resource(pumps);
        configure(world);
    });
    (world, feature, source)
}

fn draw(gpu: &GpuDevice, world: &World, feature: &dyn AcaciaRenderFeature) -> Vec<u8> {
    render_prepared(gpu, world, feature, OUTPUT, CanvasMode::Overlay, [SIZE; 2])
}

fn bind_group(world: &World, source: UIDynamicSourceId) -> acacia_gpu::api::BindGroup {
    world
        .resource::<UIGpuBuffers>()
        .image_bind_group(&UIImageSource::Dynamic(source), UIImageSampler::Pixelated)
        .expect("the source is resident")
        .clone()
}

#[test]
fn a_texture_source_paints_the_pixels_an_uploaded_frame_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (world, feature, _) = world_with(&gpu, UIDynamicSourceFormat::Rgba8, pixels_pump, |_| {});
    let uploaded = draw(&gpu, &world, feature.as_ref());
    assert_pixel(&uploaded, [24, 16], [255, 0, 0, 255], 1);
    assert_pixel(&uploaded, [24, 32], [0, 128, 0, 255], 2);
    assert_pixel(&uploaded, [4, 4], [0, 0, 0, 255], 1);

    let bgra: Vec<u8> = FRAME
        .chunks(4)
        .flat_map(|texel| [texel[2], texel[1], texel[0], texel[3]])
        .collect();
    for (format, texels) in [
        (TextureFormat::Rgba8UnormSrgb, FRAME.to_vec()),
        (TextureFormat::Bgra8UnormSrgb, bgra),
    ] {
        let (mut producer, consumer) = exchange(&gpu, format);
        produce(&gpu, &mut producer, &texels);
        let (world, feature, _) = world_with(&gpu, UIDynamicSourceFormat::Texture, texture_pump, |world| {
            world.insert_resource(Exchanged {
                consumer,
                refusals: Mutex::new(Vec::new()),
            });
        });
        assert!(world.resource::<Exchanged>().refusals.lock().unwrap().is_empty());
        let sampled = draw(&gpu, &world, feature.as_ref());
        assert_eq!(sampled, uploaded, "a {format:?} texture source");
    }
}

#[test]
fn a_texture_source_rebinds_only_for_a_new_frame_and_hands_the_old_one_back() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut producer, consumer) = exchange(&gpu, TextureFormat::Rgba8UnormSrgb);
    produce(&gpu, &mut producer, &FRAME);
    let (mut world, feature, source) = world_with(&gpu, UIDynamicSourceFormat::Texture, texture_pump, |world| {
        world.insert_resource(Exchanged {
            consumer,
            refusals: Mutex::new(Vec::new()),
        });
    });
    let first = bind_group(&world, source);
    draw(&gpu, &world, feature.as_ref());

    ui_gpu_upload_system(&mut world);
    assert!(
        bind_group(&world, source) == first,
        "the same frame is sampled through the same bind group"
    );

    let green = [0, 255, 0, 255].repeat(8);
    produce(&gpu, &mut producer, &green);
    gpu.poll_wait().unwrap();
    assert!(
        producer.acquire(4, 2).unwrap().is_none(),
        "the frame paint holds is not written while the new one is shown"
    );

    ui_gpu_upload_system(&mut world);
    assert!(
        bind_group(&world, source) != first,
        "a new frame is sampled through a new bind group"
    );
    assert_eq!(world.resource::<UIGpuBuffers>().dynamic_revision(source), Some(2));
    let pixels = draw(&gpu, &world, feature.as_ref());
    assert_pixel(&pixels, [24, 16], [0, 255, 0, 255], 1);

    gpu.poll_wait().unwrap();
    assert!(
        producer.acquire(4, 2).unwrap().is_some(),
        "the frame paint stopped sampling is handed back to the producer"
    );
}

#[test]
fn a_texture_from_another_device_is_refused() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let other = GpuDevice::new_with_config(&acacia_gpu::test_helpers::gpu_test_graphics_config())
        .expect("a second device on the test adapter");
    let (mut producer, consumer) = exchange(&other, TextureFormat::Rgba8UnormSrgb);
    produce(&other, &mut producer, &FRAME);
    let (world, _, source) = world_with(&gpu, UIDynamicSourceFormat::Texture, texture_pump, |world| {
        world.insert_resource(Exchanged {
            consumer,
            refusals: Mutex::new(Vec::new()),
        });
    });

    let exchanged = world.resource::<Exchanged>();
    let refusals = exchanged.refusals.lock().unwrap();
    assert!(
        matches!(refusals[..], [UIDynamicSourceError::ForeignDevice]),
        "{:?}",
        refusals.iter().map(ToString::to_string).collect::<Vec<_>>()
    );
    assert!(!world.resource::<UIGpuBuffers>().has_dynamic_source(source));
}

#[test]
fn an_nv12_exchange_source_matches_the_planar_yuv_reference() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let Some(caps) = gpu.texture_format_capabilities(TextureFormat::Nv12) else {
        return;
    };
    if !caps
        .allowed_usages
        .contains(acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST)
    {
        return;
    }

    const Y_PLANE: [u8; 8] = [200, 150, 100, 50, 80, 120, 160, 220];
    const U_PLANE: [u8; 2] = [40, 210];
    const V_PLANE: [u8; 2] = [220, 50];
    const UV_INTERLEAVED: [u8; 4] = [U_PLANE[0], V_PLANE[0], U_PLANE[1], V_PLANE[1]];
    // Column-major BT.709 limited-range YCbCr -> R'G'B' matrix.
    const YUV_MATRIX: [f32; 16] = [
        1.164_383, 1.164_383, 1.164_383, 0.0, 0.0, -0.213_249, 2.112_402, 0.0, 1.792_741, -0.532_909, 0.0, 0.0,
        -0.972_945, 0.301_483, -1.133_402, 1.0,
    ];
    const IDENTITY_GAMUT: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    const SRGB_TRANSFER: [f32; 4] = [1.055, 0.04045, 2.4, 12.92];
    const SAMPLE_TRANSFORM: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    fn planar_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
        for (source, _) in world.resource::<UIDynamicImageSources>().iter() {
            sink.submit(
                source,
                UIDynamicFrame {
                    width: 4,
                    height: 2,
                    revision: 1,
                    payload: UIDynamicFramePayload::Yuv420Planar(UIDynamicPlanarFrame {
                        y: &Y_PLANE,
                        u: &U_PLANE,
                        v: &V_PLANE,
                        y_stride: 4,
                        uv_stride: 2,
                        yuv_conversion_matrix: YUV_MATRIX,
                        gamut_conversion_matrix: IDENTITY_GAMUT,
                        src_transfer_function: SRGB_TRANSFER,
                        sample_transform: SAMPLE_TRANSFORM,
                    }),
                },
            )
            .unwrap();
        }
    }

    struct PinnedNv12 {
        frame: acacia_gpu::ExchangeFrame,
        consumer: acacia_gpu::TextureConsumer,
        refusals: Mutex<Vec<UIDynamicSourceError>>,
    }
    impl acacia_ecs::Resource for PinnedNv12 {}

    fn nv12_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
        let pinned = world.resource::<PinnedNv12>();
        let frame = &pinned.frame;
        for (source, _) in world.resource::<UIDynamicImageSources>().iter() {
            let offered = UIDynamicFrame {
                width: frame.width,
                height: frame.height,
                revision: frame.generation,
                payload: UIDynamicFramePayload::Nv12(UIDynamicNv12Frame {
                    frame,
                    consumer: &pinned.consumer,
                    yuv_conversion_matrix: YUV_MATRIX,
                    gamut_conversion_matrix: IDENTITY_GAMUT,
                    src_transfer_function: SRGB_TRANSFER,
                    sample_transform: SAMPLE_TRANSFORM,
                }),
            };
            if let Err(refusal) = sink.submit(source, offered) {
                pinned.refusals.lock().unwrap().push(refusal);
            }
        }
    }

    let (planar_world, planar_feature, _) = world_with(&gpu, UIDynamicSourceFormat::Yuv420Planar, planar_pump, |_| {});
    let planar_pixels = draw(&gpu, &planar_world, planar_feature.as_ref());

    let (mut producer, consumer) = exchange(&gpu, TextureFormat::Nv12);
    let slot = producer.acquire(4, 2).unwrap().expect("spare Nv12 slot");
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: slot.texture(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::Plane0,
        },
        &Y_PLANE,
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(2),
        },
        acacia_rhi::Extent3d {
            width: 4,
            height: 2,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: slot.texture(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::Plane1,
        },
        &UV_INTERLEAVED,
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        acacia_rhi::Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    let published = producer.publish(slot);

    let (mut nv12_world, nv12_feature, _) = world_with(&gpu, UIDynamicSourceFormat::Nv12, nv12_pump, |world| {
        world.insert_resource(PinnedNv12 {
            frame: published,
            consumer,
            refusals: Mutex::new(Vec::new()),
        });
    });
    assert!(nv12_world.resource::<PinnedNv12>().refusals.lock().unwrap().is_empty());
    let nv12_pixels = draw(&gpu, &nv12_world, nv12_feature.as_ref());

    assert_eq!(nv12_pixels.len(), planar_pixels.len());
    for (index, (actual, expected)) in nv12_pixels.iter().zip(planar_pixels.iter()).enumerate() {
        assert!(
            actual.abs_diff(*expected) <= 1,
            "byte {index} mismatch: nv12={actual}, planar={expected}"
        );
    }
    // Verify chromatic rendering landed rather than a blank canvas.
    assert_ne!(
        &nv12_pixels[(20 * SIZE as usize + 12) * 4..(20 * SIZE as usize + 12) * 4 + 3],
        &[0, 0, 0]
    );

    // Once the producer publishes a newer slot, re-submitting the unchanged
    // resident NV12 frame on a subsequent UI upload must keep its slot lent.
    let next_slot = producer.acquire(4, 2).unwrap().expect("second spare Nv12 slot");
    producer.publish(next_slot);
    ui_gpu_upload_system(&mut nv12_world);
    gpu.poll_wait().unwrap();
    assert!(
        !producer.is_spare(0).unwrap(),
        "an unchanged resident NV12 frame stays lent across subsequent UI uploads"
    );
}

#[test]
fn shared_asset_and_texture_store_sources_reuse_one_engine_texture() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut world, _feature) = configured_world(&gpu, UIDrawList::new(), OUTPUT, CanvasMode::Overlay, |_| {});
    let pipelines = world.remove_resource::<UIPipelines>().unwrap();
    let bindings = pipelines.bindings();
    let buffers = world.resource_mut::<UIGpuBuffers>();
    let image = acacia_image::Texture {
        width: 2,
        height: 2,
        format: acacia_image::ImageFormat::Rgba8,
        data: vec![255; 16],
        mips: Vec::new(),
    };
    let asset_id = acacia_core::AssetId::new();
    let first = UIImageSource::Asset("sprite/a".to_string());
    let second = UIImageSource::Asset("sprite/b".to_string());
    assert!(
        buffers
            .ensure_asset_image_source_texture(&gpu, bindings, &first, asset_id, &image)
            .unwrap()
    );
    assert!(
        buffers
            .ensure_asset_image_source_texture(&gpu, bindings, &second, asset_id, &image)
            .unwrap()
    );
    assert_eq!(buffers.image_source_size(&first), Some([2, 2]));
    assert_eq!(buffers.image_source_size(&second), Some([2, 2]));
    assert_eq!(
        format!("{:?}", buffers.image_source_view(&first).unwrap()),
        format!("{:?}", buffers.image_source_view(&second).unwrap()),
        "two UI sources referencing one AssetId share the same engine GPU texture view"
    );

    let mut store = acacia_gpu::TextureStore::new();
    let stored = acacia_render::texture_upload::upload_image_texture(
        &gpu,
        &mut store,
        &image,
        acacia_core::TextureColorSpace::Srgb,
        "shared_ui_store_tex",
    )
    .expect("texture uploads into TextureStore");
    let external = UIImageSource::Asset("atlas/shared".to_string());
    assert!(
        buffers
            .bind_gpu_texture(&gpu, bindings, &external, &store, stored)
            .unwrap()
    );
    assert_eq!(
        format!("{:?}", buffers.image_source_view(&external).unwrap()),
        format!("{:?}", store.view(stored).unwrap()),
        "bind_gpu_texture binds the TextureStore view directly without copying"
    );
}
