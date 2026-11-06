use std::sync::Mutex;

use super::{CanvasMode, SIZE, assert_pixel, configured_world, gallery, render_prepared};
use acacia_ecs::World;
use acacia_gpu::{GpuDevice, TextureFormat};
use acacia_render::feature::RenderFeature;
use acacia_ui_paint::*;

const OUTPUT: TextureFormat = TextureFormat::Rgba8Unorm;

/// A 4x2 frame: an opaque red row over a half-transparent green one, with the
/// green's alpha straight rather than premultiplied.
const FRAME: [u8; 32] = [
    255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 0, 255, 0, 128, 0, 255, 0, 128,
    0, 255, 0, 128, 0, 255, 0, 128,
];

struct Exchanged {
    consumer: acacia_gpu::TextureConsumer,
    refusals: Mutex<Vec<UiDynamicSourceRefusal>>,
}
impl acacia_ecs::Resource for Exchanged {}

/// Offers the exchange's latest frame every frame, as a viewport would.
fn texture_pump(world: &World, sink: &mut UiDynamicFrameSink<'_>) {
    let exchanged = world.resource::<Exchanged>();
    let Some(frame) = exchanged.consumer.latest() else {
        return;
    };
    for (source, _) in world.resource::<UiDynamicImageSources>().iter() {
        let offered = UiDynamicFrame {
            width: frame.width,
            height: frame.height,
            revision: frame.generation,
            payload: UiDynamicFramePayload::Texture(UiDynamicTextureFrame {
                frame: &frame,
                consumer: &exchanged.consumer,
            }),
        };
        if let Err(refusal) = sink.submit(source, offered) {
            exchanged.refusals.lock().unwrap().push(refusal);
        }
    }
}

fn pixels_pump(world: &World, sink: &mut UiDynamicFrameSink<'_>) {
    for (source, _) in world.resource::<UiDynamicImageSources>().iter() {
        sink.submit(
            source,
            UiDynamicFrame {
                width: 4,
                height: 2,
                revision: 1,
                payload: UiDynamicFramePayload::Rgba8(&FRAME),
            },
        )
        .unwrap();
    }
}

fn exchange(
    gpu: &GpuDevice,
    format: TextureFormat,
) -> (acacia_gpu::TextureProducer, acacia_gpu::TextureConsumer) {
    acacia_gpu::texture_exchange(
        gpu,
        acacia_gpu::TextureExchangeDescriptor {
            label: "ui texture source test",
            format,
            usage: acacia_gpu::TextureUsages::COPY_DST,
            slots: 2,
        },
    )
}

/// Renders `pixels` into a spare slot the way a producer's render would land
/// there, and publishes it.
fn produce(gpu: &GpuDevice, producer: &mut acacia_gpu::TextureProducer, pixels: &[u8]) {
    let slot = producer
        .acquire(4, 2)
        .unwrap()
        .expect("a spare slot to produce into");
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: slot.texture(),
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d::default(),
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        pixels,
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(16),
            rows_per_image: Some(2),
        },
        acacia_gpu::api::Extent3d {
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
    format: UiDynamicSourceFormat,
    pump: UiDynamicFramePump,
    configure: impl FnOnce(&mut World),
) -> (World, Box<dyn RenderFeature>, UiDynamicSourceId) {
    let mut authored = gallery::authored("", "", true, SIZE);
    let list = authored.remove_resource::<UiDrawList>().unwrap();
    let entries = authored.remove_resource::<UiOverlayDrawList>().unwrap();
    let source = list
        .batches
        .iter()
        .find_map(|batch| match batch.image_source {
            Some(UiImageSource::Dynamic(source)) => Some(source),
            _ => None,
        })
        .expect("the authored image is a dynamic source");
    let (world, feature) = configured_world(gpu, list, OUTPUT, CanvasMode::Overlay, |world| {
        world.insert_resource(entries);
        world.insert_resource(acacia_loader::AssetServer::new());
        let mut sources = UiDynamicImageSources::new();
        sources.register(source, format);
        world.insert_resource(sources);
        let mut pumps = UiDynamicFramePumps::new();
        pumps.register(pump);
        world.insert_resource(pumps);
        configure(world);
    });
    (world, feature, source)
}

fn draw(gpu: &GpuDevice, world: &World, feature: &dyn RenderFeature) -> Vec<u8> {
    render_prepared(gpu, world, feature, OUTPUT, CanvasMode::Overlay, [SIZE; 2])
}

fn bind_group(world: &World, source: UiDynamicSourceId) -> acacia_gpu::api::BindGroup {
    world
        .resource::<UiGpuBuffers>()
        .image_bind_group(&UiImageSource::Dynamic(source), UiImageSampler::Pixelated)
        .expect("the source is resident")
        .clone()
}

#[test]
fn a_texture_source_paints_the_pixels_an_uploaded_frame_does() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (world, feature, _) = world_with(&gpu, UiDynamicSourceFormat::Rgba8, pixels_pump, |_| {});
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
        let (world, feature, _) = world_with(
            &gpu,
            UiDynamicSourceFormat::Texture,
            texture_pump,
            |world| {
                world.insert_resource(Exchanged {
                    consumer,
                    refusals: Mutex::new(Vec::new()),
                });
            },
        );
        assert!(
            world
                .resource::<Exchanged>()
                .refusals
                .lock()
                .unwrap()
                .is_empty()
        );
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
    let (mut world, feature, source) = world_with(
        &gpu,
        UiDynamicSourceFormat::Texture,
        texture_pump,
        |world| {
            world.insert_resource(Exchanged {
                consumer,
                refusals: Mutex::new(Vec::new()),
            });
        },
    );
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
    assert_eq!(
        world.resource::<UiGpuBuffers>().dynamic_revision(source),
        Some(2)
    );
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
    let (world, _, source) = world_with(
        &gpu,
        UiDynamicSourceFormat::Texture,
        texture_pump,
        |world| {
            world.insert_resource(Exchanged {
                consumer,
                refusals: Mutex::new(Vec::new()),
            });
        },
    );

    let exchanged = world.resource::<Exchanged>();
    let refusals = exchanged.refusals.lock().unwrap();
    assert!(
        matches!(refusals[..], [UiDynamicSourceRefusal::ForeignDevice]),
        "{:?}",
        refusals.iter().map(ToString::to_string).collect::<Vec<_>>()
    );
    assert!(!world.resource::<UiGpuBuffers>().has_dynamic_source(source));
}
