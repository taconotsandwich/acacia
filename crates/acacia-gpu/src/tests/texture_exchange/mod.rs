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

    assert!(producer
        .acquire_at(4, 4, submission(u64::MAX))
        .unwrap()
        .is_none());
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
