use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::audio_processor_fixture::{
    Counters, descriptor, parameters, spatial_descriptor,
};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::atomic::Ordering;

#[test]
fn processor_factory_admission_precedes_metadata_copies_and_context_ownership() {
    let memory = AudioMemory::default();
    let counts = Arc::new(Counters::default());
    let parameters = parameters();
    let descriptor = descriptor(&counts, &parameters);
    for category in [None, Some(AudioMemoryCategory::Dsp)] {
        memory.set_limit(category, 0).unwrap();
        let operations = measure_memory_operations(|| {
            // SAFETY: the descriptor and its parameters outlive the call.
            let result =
                unsafe { NativeDspFactory::from_descriptor("budgeted", &descriptor, &memory) };
            assert!(matches!(result, Err(AudioError::MemoryBudget { .. })));
        });
        assert_eq!(operations, MemoryOperations::default());
        assert_eq!(counts.released.load(Ordering::Relaxed), 0);
        assert_eq!(counts.created.load(Ordering::Relaxed), 0);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(category, u64::MAX).unwrap();
    }
    let mut factory = None;
    let operations = measure_memory_operations(|| {
        // SAFETY: the descriptor and its parameters outlive the call.
        let created =
            unsafe { NativeDspFactory::from_descriptor("budgeted", &descriptor, &memory) };
        factory = Some(created.unwrap());
    });
    let reserved = memory.usage(None).reserved_bytes;
    assert_eq!(reserved, operations.allocated_bytes);
    assert_eq!(operations.deallocations, 0);
    drop(parameters);
    let factory = factory.unwrap();
    let retained = factory.clone();
    drop(factory);
    assert_eq!(retained.name(), "budgeted");
    assert_eq!(
        retained.parameters()[3].default_value(),
        DspValue::from(&[1][..])
    );
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn processor_instance_uses_its_runtime_budget_before_foreign_creation() {
    let definitions = AudioMemory::default();
    let runtime = AudioMemory::default();
    let counts = Arc::new(Counters::default());
    let parameters = parameters();
    let descriptor = descriptor(&counts, &parameters);
    // SAFETY: the descriptor and its parameters outlive the call.
    let factory =
        unsafe { NativeDspFactory::from_descriptor("budgeted", &descriptor, &definitions) };
    let factory = factory.unwrap();
    runtime.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            factory.create(16, 2, 48_000, &runtime),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    runtime.set_limit(None, u64::MAX).unwrap();
    let mut effect = None;
    let operations = measure_memory_operations(|| {
        effect = Some(factory.create(16, 2, 48_000, &runtime).unwrap())
    });
    let reserved = runtime.usage(None).reserved_bytes;
    assert_eq!(
        reserved,
        operations.allocated_bytes
            - acacia_benchmark_support::audio_processor_fixture::instance_bytes() as u64
    );
    let mut effect = effect.unwrap();
    runtime.set_limit(None, reserved).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(effect.set_param(3, DspValue::from(&[2; 8][..])));
        effect.process(&mut [1.0; 32], 16, 2, 48_000, None);
        effect.reset();
    });
    assert_eq!(operations, MemoryOperations::default());
    drop(factory);
    assert!(definitions.usage(None).reserved_bytes > 0);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(effect);
    assert_eq!(runtime.usage(None).reserved_bytes, 0);
    assert_eq!(definitions.usage(None).reserved_bytes, 0);
    assert_eq!(counts.created.load(Ordering::Relaxed), 1);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn failed_foreign_processor_creation_releases_prepared_host_storage() {
    let definitions = AudioMemory::default();
    let runtime = AudioMemory::default();
    let counts = Arc::new(Counters::default());
    let parameters = parameters();
    let descriptor = descriptor(&counts, &parameters);
    // SAFETY: the descriptor and its parameters outlive the call.
    let factory =
        unsafe { NativeDspFactory::from_descriptor("budgeted", &descriptor, &definitions) };
    let factory = factory.unwrap();
    counts.create_fails.store(true, Ordering::Relaxed);
    assert!(factory.create(16, 2, 48_000, &runtime).is_err());
    assert_eq!(runtime.usage(None).reserved_bytes, 0);
    assert_eq!(counts.created.load(Ordering::Relaxed), 1);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    counts.create_fails.store(false, Ordering::Relaxed);
    counts.setter_fails.store(true, Ordering::Relaxed);
    assert!(factory.create(16, 2, 48_000, &runtime).is_err());
    assert_eq!(runtime.usage(None).reserved_bytes, 0);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 2);
    drop(factory);
    assert_eq!(definitions.usage(None).reserved_bytes, 0);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn spatializer_factory_and_instance_keep_separate_budget_owners() {
    let definitions = AudioMemory::default();
    let runtime = AudioMemory::default();
    let counts = Arc::new(Counters::default());
    let descriptor = spatial_descriptor(&counts);
    definitions.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        // SAFETY: the descriptor outlives the call.
        let result = unsafe {
            NativeSpatializerFactory::from_descriptor("budgeted", &descriptor, &definitions)
        };
        assert!(matches!(result, Err(AudioError::MemoryBudget { .. })));
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    definitions.set_limit(None, u64::MAX).unwrap();
    let mut factory = None;
    let operations = measure_memory_operations(|| {
        // SAFETY: the descriptor outlives the call.
        let created = unsafe {
            NativeSpatializerFactory::from_descriptor("budgeted", &descriptor, &definitions)
        };
        factory = Some(created.unwrap());
    });
    assert_eq!(
        definitions.usage(None).reserved_bytes,
        operations.allocated_bytes
    );
    let factory = factory.unwrap();
    runtime.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            factory.create(48_000, &runtime),
            Err(AudioError::MemoryBudget { .. })
        ))
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    runtime.set_limit(None, u64::MAX).unwrap();
    let mut renderer = None;
    let operations =
        measure_memory_operations(|| renderer = Some(factory.create(48_000, &runtime).unwrap()));
    assert_eq!(
        runtime.usage(None).reserved_bytes,
        operations.allocated_bytes
            - acacia_benchmark_support::audio_processor_fixture::instance_bytes() as u64
    );
    drop(factory);
    assert!(definitions.usage(None).reserved_bytes > 0);
    let mut renderer = renderer.unwrap();
    let operations = measure_memory_operations(|| {
        renderer.set_direction(0.25, 0.0);
        renderer.process([1.0; 2]);
        renderer.reset();
    });
    assert_eq!(operations, MemoryOperations::default());
    drop(renderer);
    assert_eq!(runtime.usage(None).reserved_bytes, 0);
    assert_eq!(definitions.usage(None).reserved_bytes, 0);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}
