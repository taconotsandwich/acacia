use super::*;
use crate::voice::monitor::{VoiceMonitorInternal, VoiceStatus};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[test]
fn delivery_queue_owner_is_admitted_and_shared_clones_keep_it_charged() {
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    assert!(matches!(
        DeliveryQueue::new(&memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let delivery = DeliveryQueue::new(&memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    assert_eq!(
        bytes,
        acacia_audio_core::memory::arc_storage_bytes::<DeliveryData>() as u64
    );
    let clone = delivery.clone();
    drop(delivery);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(clone);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn monitor_prepares_delivery_capacity_before_admission_and_routing_reuses_it() {
    let memory = AudioMemory::default();
    let owner = acacia_audio_core::memory::arc_storage_bytes::<super::super::MonitorData>() as u64;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), owner)
        .unwrap();
    assert!(matches!(
        VoiceMonitor::new(&[], 48_000, 0.0, 0.0, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let mut monitor = VoiceMonitor::new(&[], 48_000, 0.0, 0.0, &memory).unwrap();
    let delivery = DeliveryQueue::new(&memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), bytes)
        .unwrap();
    monitor.route_delivery(delivery.clone());
    monitor.route_delivery(delivery.clone());
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop((monitor, delivery));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn queued_playback_retains_delivery_capacity_after_route_and_queue_release() {
    let memory = AudioMemory::default();
    let delivery = DeliveryQueue::new(&memory).unwrap();
    let queue_bytes = memory.usage(None).reserved_bytes;
    delivery.prepare(1, 0).unwrap();
    let payload_bytes = memory.usage(None).reserved_bytes - queue_bytes;
    let mut monitor = VoiceMonitor::new(&[0.0], 48_000, 0.0, 0.0, &memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), bytes)
        .unwrap();
    monitor.route_delivery(delivery.clone());
    monitor.record_progress(
        crate::voice::monitor::RenderProgress {
            start: 0.0,
            end: 1.0 / 48_000.0,
            step: 1.0 / 48_000.0,
            frames: 1,
            dsp_sample: 0,
            loop_region: None,
            looping: false,
        },
        None,
    );
    drop(monitor);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let mut batch = PlaybackBatch::default();
    delivery.take(&mut batch);
    drop(delivery);
    assert_eq!(memory.usage(None).reserved_bytes, bytes - queue_bytes);
    batch.consume(0, 1);
    batch.finish();
    assert_eq!(memory.usage(None).reserved_bytes, payload_bytes);
    drop(batch);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn delivery_payload_admission_rolls_back_both_arrays_and_transfer_does_not_allocate() {
    let memory = AudioMemory::default();
    let delivery = DeliveryQueue::new(&memory).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    let publications = 4 * size_of::<super::Publication>() as u64;
    memory.set_limit(None, baseline + publications).unwrap();
    assert!(matches!(
        delivery.prepare(4, 4),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert!(delivery.0.publications.lock().unwrap().is_empty());
    assert!(delivery.0.streams.lock().unwrap().is_empty());
    memory.set_limit(None, u64::MAX).unwrap();
    delivery.prepare(4, 4).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let mut batch = PlaybackBatch::default();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        delivery.take(&mut batch);
        batch.consume(0, 1);
        batch.finish();
        delivery.take(&mut batch);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop((delivery, batch));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn cancellation_before_rendering_retires_without_waiting_for_a_paused_device() {
    let delivery = DeliveryQueue::default();
    delivery.prepare(1, 0).unwrap();
    delivery.set_consumed(32);
    for _ in 0..1024 {
        let mut monitor = VoiceMonitor::default();
        let public = monitor.clone();
        monitor.route_delivery(delivery.clone());
        monitor.update(PlaybackState::Playing, 1024);
        monitor.update(PlaybackState::Paused, 1024);
        monitor.update(PlaybackState::Playing, 1024);
        assert_eq!(delivery.0.publications.lock().unwrap().len(), 1);
        monitor.update(PlaybackState::Stopped, 1024);
        assert_eq!(
            public.read(),
            VoiceStatus {
                state: PlaybackState::Stopped,
                dsp_sample: 32
            }
        );
        assert!(delivery.0.publications.lock().unwrap().is_empty());
    }
}
