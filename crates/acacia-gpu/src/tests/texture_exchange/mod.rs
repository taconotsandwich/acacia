use std::time::{Duration, Instant};

use super::*;
use crate::api::{
    Color, CommandEncoderDescriptor, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp,
};
use crate::test_helpers::{track_gpu_test_thread, try_init_gpu};

fn descriptor(slots: usize) -> TextureExchangeDescriptor {
    TextureExchangeDescriptor {
        label: "texture exchange test",
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        slots,
    }
}

fn submission(value: u64) -> Option<SubmissionId> {
    SubmissionId::new(value)
}

fn clear(gpu: &GpuDevice, slot: &ExchangeSlot, color: Color) -> SubmissionId {
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("texture exchange clear"),
    });
    {
        let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("texture exchange clear"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: slot.view(),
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
    gpu.submit(encoder.finish())
        .expect("submit texture exchange clear")
}

/// Acquires a 4x4 slot with every sampling complete and publishes it.
fn publish_at(producer: &mut TextureProducer, completed: Option<SubmissionId>) -> usize {
    let slot = producer
        .acquire_at(4, 4, completed)
        .unwrap()
        .expect("a spare slot");
    let index = slot.index;
    producer.publish(slot);
    index
}

fn spare_index(producer: &mut TextureProducer, completed: Option<SubmissionId>) -> Option<usize> {
    producer
        .acquire_at(4, 4, completed)
        .unwrap()
        .map(|slot| slot.index)
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn a_frame_published_on_one_thread_is_sampled_on_another() {
    let Some(gpu) = try_init_gpu() else { return };
    assert_send_sync::<TextureProducer>();
    assert_send_sync::<TextureConsumer>();
    assert_send_sync::<ExchangeFrame>();
    let (mut producer, consumer) = texture_exchange(&gpu, descriptor(3));

    let producer_gpu = gpu.clone();
    let produced = std::thread::spawn(move || {
        track_gpu_test_thread();
        let slot = producer
            .acquire(4, 2)
            .unwrap()
            .expect("a fresh exchange has spare slots");
        clear(
            &producer_gpu,
            &slot,
            Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
        );
        producer.publish(slot);
    });
    let consumer_gpu = gpu.clone();
    let sampled = std::thread::spawn(move || {
        track_gpu_test_thread();
        let deadline = Instant::now() + Duration::from_secs(10);
        let frame = loop {
            if let Some(frame) = consumer.latest() {
                break frame;
            }
            assert!(
                Instant::now() < deadline,
                "the consumer saw no published frame"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        let pixels = pollster::block_on(crate::read_texture_rgba8(
            &consumer_gpu,
            &frame.texture,
            frame.width,
            frame.height,
        ));
        (frame, pixels)
    });
    produced.join().unwrap();
    let (frame, pixels) = sampled.join().unwrap();

    assert_eq!(frame.generation, 1);
    assert_eq!((frame.width, frame.height), (4, 2));
    assert_eq!(frame.format, TextureFormat::Rgba8Unorm);
    assert_eq!(frame.device, gpu.id());
    assert_eq!(pixels, [255, 0, 0, 255].repeat(8));
}

#[test]
fn a_sampled_slot_is_reused_only_after_its_sampling_completes() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange(&gpu, descriptor(2));
    let first = publish_at(&mut producer, None);
    let frame = consumer.latest().expect("a published frame");
    publish_at(&mut producer, None);
    consumer.mark_sampled(frame.generation, submission(10).unwrap());

    assert_eq!(
        spare_index(&mut producer, submission(9)),
        None,
        "a slot whose sampling has not completed is not written"
    );
    assert_eq!(spare_index(&mut producer, submission(10)), Some(first));
}

#[test]
fn a_slot_lent_to_the_consumer_is_not_reused_before_it_is_marked() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange(&gpu, descriptor(2));
    let first = publish_at(&mut producer, None);
    let frame = consumer.latest().expect("a published frame");
    publish_at(&mut producer, None);

    assert_eq!(
        spare_index(&mut producer, submission(u64::MAX)),
        None,
        "a frame the consumer may still be recording is not written"
    );
    consumer.mark_sampled(frame.generation, submission(3).unwrap());
    assert_eq!(spare_index(&mut producer, submission(3)), Some(first));
}

#[test]
fn a_later_mark_releases_a_frame_that_was_never_reported() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange(&gpu, descriptor(3));
    let first = publish_at(&mut producer, None);
    consumer.latest().expect("a published frame");
    publish_at(&mut producer, None);
    let second = consumer.latest().expect("a published frame");
    publish_at(&mut producer, None);
    assert_eq!(spare_index(&mut producer, submission(u64::MAX)), None);

    consumer.mark_sampled(second.generation, submission(7).unwrap());

    assert_eq!(
        spare_index(&mut producer, submission(6)),
        None,
        "the unreported frame counts as sampled by the later submission"
    );
    assert_eq!(spare_index(&mut producer, submission(7)), Some(first));
}

#[test]
fn a_resized_frame_shows_the_old_texture_until_the_new_one_is_published() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange(&gpu, descriptor(2));
    publish_at(&mut producer, None);

    let resized = producer
        .acquire_at(8, 6, None)
        .unwrap()
        .expect("a spare slot");
    assert_eq!(
        (resized.texture().width(), resized.texture().height()),
        (8, 6)
    );
    let shown = consumer.latest().expect("the old frame");
    assert_eq!((shown.width, shown.height), (4, 4));
    consumer.mark_sampled(shown.generation, submission(1).unwrap());

    producer.publish(resized);
    let shown = consumer.latest().expect("the resized frame");
    assert_eq!((shown.width, shown.height), (8, 6));
    assert_eq!((shown.texture.width(), shown.texture.height()), (8, 6));
}

#[test]
fn the_producer_skips_a_frame_when_every_spare_slot_is_busy() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange(&gpu, descriptor(3));
    publish_at(&mut producer, None);
    consumer.latest().expect("a published frame");
    publish_at(&mut producer, None);
    consumer.latest().expect("a published frame");
    publish_at(&mut producer, None);

    assert!(
        producer
            .acquire_at(4, 4, submission(u64::MAX))
            .unwrap()
            .is_none()
    );
    assert!(
        producer.acquire_at(0, 4, None).unwrap().is_none(),
        "an empty frame is skipped"
    );
}

#[test]
fn an_abandoned_slot_is_reclaimed_by_the_next_acquire() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, _consumer) = texture_exchange(&gpu, descriptor(2));
    publish_at(&mut producer, None);
    let abandoned = spare_index(&mut producer, None).expect("the spare slot");

    assert_eq!(spare_index(&mut producer, None), Some(abandoned));
}

#[test]
fn trim_keeps_only_the_shown_texture() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange(&gpu, descriptor(3));
    publish_at(&mut producer, None);
    publish_at(&mut producer, None);
    let shown = publish_at(&mut producer, None);

    producer.trim();

    let exchange = producer.shared.lock().unwrap();
    for (index, slot) in exchange.slots.iter().enumerate() {
        assert_eq!(slot.target.is_some(), index == shown, "slot {index}");
    }
    drop(exchange);
    assert_eq!(consumer.latest().expect("the shown frame").generation, 3);
}

#[test]
fn a_slot_is_written_again_once_the_device_completes_its_sampling() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange(&gpu, descriptor(2));
    let black = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let slot = producer.acquire(4, 4).unwrap().expect("a spare slot");
    let first = slot.index;
    clear(&gpu, &slot, black);
    producer.publish(slot);
    let frame = consumer.latest().expect("a published frame");
    let slot = producer.acquire(4, 4).unwrap().expect("a spare slot");
    clear(&gpu, &slot, black);
    producer.publish(slot);

    let sampling = gpu
        .submit(
            gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("texture exchange sampling"),
            })
            .finish(),
        )
        .unwrap();
    consumer.mark_sampled(frame.generation, sampling);
    gpu.poll_wait().unwrap();

    let slot = producer
        .acquire(4, 4)
        .unwrap()
        .expect("the sampled slot is spare once its sampling completed");
    assert_eq!(slot.index, first);
}

fn given_textures(gpu: &GpuDevice, count: usize) -> Vec<Texture> {
    (0..count)
        .map(|_| {
            gpu.create_texture(&TextureDescriptor {
                label: Some("texture exchange given slot"),
                size: Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            })
            .expect("create a given slot texture")
        })
        .collect()
}

#[test]
fn an_exchange_over_given_textures_publishes_the_slot_it_is_told() {
    let Some(gpu) = try_init_gpu() else { return };
    let textures = given_textures(&gpu, 3);
    let (mut producer, consumer) = texture_exchange_over(&gpu, textures.clone());

    let slot = producer
        .acquire_slot_at(2, None)
        .expect("every given slot is spare at first");
    assert_eq!(slot.index(), 2);
    producer.publish(slot);

    let frame = consumer.latest().expect("the published frame");
    assert_eq!(frame.texture.raw(), textures[2].raw());
    assert_eq!((frame.width, frame.height, frame.generation), (4, 4, 1));
}

#[test]
fn an_exchange_over_given_textures_never_makes_or_frees_one() {
    let Some(gpu) = try_init_gpu() else { return };
    let textures = given_textures(&gpu, 3);
    let (mut producer, _consumer) = texture_exchange_over(&gpu, textures.clone());

    assert!(
        producer.acquire_at(8, 8, None).unwrap().is_none(),
        "no slot of another size is made"
    );
    let slot = producer
        .acquire_at(4, 4, None)
        .unwrap()
        .expect("a given slot of that size");
    producer.publish(slot);
    producer.trim();

    let exchange = producer.shared.lock().unwrap();
    for (slot, texture) in exchange.slots.iter().zip(&textures) {
        let target = slot
            .target
            .as_ref()
            .expect("a given slot keeps its texture");
        assert_eq!(target.texture.raw(), texture.raw());
    }
}

#[test]
fn a_given_slot_is_spare_once_it_is_neither_shown_nor_sampled() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange_over(&gpu, given_textures(&gpu, 3));
    let slot = producer.acquire_slot_at(0, None).expect("a spare slot");
    assert!(
        !producer.is_spare_at(0, None),
        "a slot acquired and not yet published is not spare"
    );
    producer.publish(slot);
    assert!(
        !producer.is_spare_at(0, None),
        "the shown slot is not spare"
    );
    let frame = consumer.latest().expect("the published frame");
    let slot = producer.acquire_slot_at(1, None).expect("a spare slot");
    producer.publish(slot);

    assert!(
        !producer.is_spare_at(0, submission(u64::MAX)),
        "a frame the consumer may still be recording is not spare"
    );
    assert!(producer.acquire_slot_at(0, submission(u64::MAX)).is_none());
    consumer.mark_sampled(frame.generation, submission(5).unwrap());
    assert!(!producer.is_spare_at(0, submission(4)));
    assert!(producer.is_spare_at(0, submission(5)));
    assert!(producer.is_spare_at(2, None));
    assert!(!producer.is_spare_at(1, submission(u64::MAX)));
}

#[test]
fn a_given_slot_is_spare_once_the_device_completes_its_sampling() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, consumer) = texture_exchange_over(&gpu, given_textures(&gpu, 2));
    let slot = producer.acquire_slot(0).unwrap().expect("a spare slot");
    producer.publish(slot);
    let frame = consumer.latest().expect("the published frame");
    let slot = producer.acquire_slot(1).unwrap().expect("a spare slot");
    producer.publish(slot);
    let sampling = gpu
        .submit(
            gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("texture exchange sampling"),
            })
            .finish(),
        )
        .unwrap();
    consumer.mark_sampled(frame.generation, sampling);

    let progress = gpu.wait_for(sampling).unwrap();
    assert!(progress.latest_completed >= Some(sampling));

    assert!(producer.is_spare(0).unwrap());
    assert!(
        !producer.is_spare(1).unwrap(),
        "the shown slot is not spare"
    );
}

#[test]
fn idle_texture_exchange_operations_do_not_poll_the_device() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut producer, _consumer) = texture_exchange_over(&gpu, given_textures(&gpu, 3));
    let before = crate::device::poll_calls_on_this_thread();
    for _ in 0..32 {
        assert!(producer.is_spare(2).unwrap());
        assert!(producer.acquire_slot(1).unwrap().is_some());
        assert!(producer.acquire(4, 4).unwrap().is_some());
    }
    assert_eq!(crate::device::poll_calls_on_this_thread(), before);
}

#[test]
fn sampled_slots_complete_without_foreground_gpu_polling() {
    let Some(_probe) = try_init_gpu() else { return };
    let config = crate::test_helpers::gpu_test_graphics_config();
    let gpu = GpuDevice::new_with_config(&config).expect("a device for this completion test");
    let (mut producer, consumer) = texture_exchange_over(&gpu, given_textures(&gpu, 2));
    let slot = producer.acquire_slot(0).unwrap().unwrap();
    producer.publish(slot);
    let frame = consumer.latest().unwrap();
    let slot = producer.acquire_slot(1).unwrap().unwrap();
    producer.publish(slot);
    let submitted = gpu
        .submit(
            gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("texture exchange completion"),
            })
            .finish(),
        )
        .unwrap();
    let before = crate::device::poll_calls_on_this_thread();
    consumer.mark_sampled(frame.generation, submitted);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !producer.is_spare(0).unwrap() {
        assert!(
            Instant::now() < deadline,
            "sampling completion was not reported"
        );
        std::thread::yield_now();
    }
    assert_eq!(crate::device::poll_calls_on_this_thread(), before);
}
