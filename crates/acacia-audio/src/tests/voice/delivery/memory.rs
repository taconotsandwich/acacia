use super::super::{DeliveryData, PlaybackBatch};
use super::*;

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
        crate::memory::arc_storage_bytes::<DeliveryData>() as u64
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
    let owner = crate::memory::arc_storage_bytes::<super::super::super::MonitorData>() as u64;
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
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
