use super::*;
use crate::NativeSpatializerFactoryInternal;

#[test]
fn spatial_callbacks_keep_direction_across_reset_and_retain_context() {
    let counts = Arc::new(Counters::default());
    let factory = spatial_factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeSpatializerFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    let mut renderer = factory
        .create(48_000, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert_eq!(renderer.latency_frames(), 3);
    assert_eq!(renderer.tail_frames(), 16);
    assert_eq!(factory.live_instances(), 1);
    let operations = measure_memory_operations(|| {
        renderer.set_direction(0.5, 0.25);
        assert_eq!(renderer.process([2.0, 4.0]), [0.0; 2]);
        renderer.process([0.0; 2]);
        renderer.process([0.0; 2]);
        assert_eq!(renderer.process([0.0; 2]), [3.5, 7.0]);
        renderer.reset();
        renderer.process([2.0, 4.0]);
        renderer.process([0.0; 2]);
        renderer.process([0.0; 2]);
        assert_eq!(renderer.process([0.0; 2]), [3.5, 7.0]);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    counts.direction_fails.store(true, Ordering::Relaxed);
    renderer.set_direction(0.0, 0.0);
    assert_eq!(renderer.process([1.0; 2]), [0.0; 2]);
    assert_eq!(factory.fault_count(), 1);
    counts.direction_fails.store(false, Ordering::Relaxed);
    renderer.reset();
    renderer.set_direction(f32::NAN, 0.0);
    assert_eq!(factory.fault_count(), 2);
    renderer.reset();
    counts.latency_changes.store(true, Ordering::Relaxed);
    renderer.set_direction(0.0, 0.0);
    assert_eq!(renderer.process([1.0; 2]), [0.0; 2]);
    assert_eq!(factory.fault_count(), 3);
    drop(factory);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(renderer);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn spatial_initialization_failure_destroys_the_instance_but_keeps_the_factory() {
    let counts = Arc::new(Counters::default());
    let factory = spatial_factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeSpatializerFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    counts.direction_fails.store(true, Ordering::Relaxed);
    assert!(
        factory
            .create(48_000, &acacia_audio_core::AudioMemory::default())
            .is_err()
    );
    assert_eq!(factory.live_instances(), 0);
    assert_eq!(factory.fault_count(), 1);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(factory);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn a_spatializer_factory_keeps_its_name_and_is_in_use_while_shared() {
    let counts = Arc::new(Counters::default());
    let factory = spatial_factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeSpatializerFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    assert_eq!(factory.name(), "native spatial");
    assert!(!factory.in_use(1));
    let clone = factory.clone();
    assert!(factory.in_use(1));
    assert!(!factory.in_use(2));
    drop(clone);
    assert!(factory.create(0, &acacia_audio_core::AudioMemory::default()).is_err());
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    let renderer = factory
        .create(48_000, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert!(factory.in_use(2));
    drop(renderer);
    assert!(!factory.in_use(1));
}
