use acacia_benchmark_support::audio_processor_fixture::*;
mod spatializer;
use crate::NativeEffectFactoryInternal;
use crate::processor::NativeEffectFactory;
use acacia_audio_effects::AudioEffectParameterValue;
use acacia_audio_plugin_api as sdk;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::{Arc, atomic::Ordering};

#[test]
fn native_parameters_are_copied_typed_and_realtime_bounded() {
    let counts = Arc::new(Counters::default());
    let factory = factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeEffectFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    let mut effect = factory
        .create(8, 2, 48_000, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert_eq!(effect.tail_samples(), 16);
    assert_eq!(effect.latency_frames(), 3);
    assert_eq!(factory.live_instances(), 1);
    assert_eq!(effect.params()[3].name, "curve");
    let mut samples = [1.0; 16];
    let mut data = [3, 4];
    let operations = measure_memory_operations(|| {
        assert!(effect.set_param(0, 0.5.into()));
        assert!(effect.set_param(1, 99.into()));
        assert!(effect.set_param(3, data.as_slice().into()));
        data.fill(0);
        effect.process(&mut samples, 8, 2, 48_000, None);
        effect.reset();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(samples, [6.0; 16]);
    assert_eq!(effect.param(1), Some(AudioEffectParameterValue::Integer(4)));
    assert_eq!(effect.param(3), Some((&[3, 4][..]).into()));
    samples.fill(1.0);
    effect.process(&mut samples, 8, 2, 48_000, None);
    assert_eq!(samples, [6.0; 16]);
    for value in [1.0.into(), true.into(), (&[0; 9][..]).into()] {
        assert!(!effect.set_param(3, value));
    }
    assert!(!effect.set_param(0, f32::NAN.into()));
    assert!(!effect.set_param(9, 0.0.into()));
    assert_eq!(factory.fault_count(), 0);
    drop(factory);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(effect);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn callback_errors_silence_until_reset_and_leave_parameter_mirrors_unchanged() {
    let counts = Arc::new(Counters::default());
    let factory = factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeEffectFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    let mut effect = factory
        .create(4, 1, 1_000, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    counts.setter_fails.store(true, Ordering::Relaxed);
    assert!(!effect.set_param(0, 2.0.into()));
    assert_eq!(effect.param(0), Some(1.0.into()));
    let mut samples = [1.0; 4];
    effect.process(&mut samples, 4, 1, 1_000, None);
    assert_eq!(samples, [0.0; 4]);
    assert_eq!(effect.tail_samples(), 0);
    assert_eq!(factory.fault_count(), 1);
    counts.setter_fails.store(false, Ordering::Relaxed);
    effect.reset();
    samples.fill(1.0);
    effect.process(&mut samples, 4, 1, 1_000, None);
    assert_eq!(samples, [1.0; 4]);
    counts.process_fails.store(true, Ordering::Relaxed);
    effect.process(&mut samples, 4, 1, 1_000, None);
    assert_eq!(samples, [0.0; 4]);
    assert_eq!(factory.fault_count(), 2);
    counts.process_fails.store(false, Ordering::Relaxed);
    counts.reset_fails.store(true, Ordering::Relaxed);
    effect.reset();
    samples.fill(1.0);
    effect.process(&mut samples, 4, 1, 1_000, None);
    assert_eq!(samples, [0.0; 4]);
    counts.reset_fails.store(false, Ordering::Relaxed);
    effect.reset();
    effect.process(&mut samples, 5, 1, 1_000, None);
    assert_eq!(factory.fault_count(), 3);
    effect.reset();
    counts.query_fails.store(true, Ordering::Relaxed);
    assert_eq!(effect.tail_samples(), 0);
    samples.fill(1.0);
    effect.process(&mut samples, 4, 1, 1_000, None);
    assert_eq!(samples, [0.0; 4]);
    assert_eq!(factory.fault_count(), 4);
}

#[test]
fn invalid_registration_keeps_context_and_failed_creation_releases_its_instance() {
    let counts = Arc::new(Counters::default());
    let mut parameters = parameters();
    let mut descriptor = descriptor(&counts, &parameters);
    descriptor.processor.abi_version += 1;
    let memory = acacia_audio_core::AudioMemory::default();
    // SAFETY: the descriptor and its parameters outlive the call.
    assert!(unsafe { NativeEffectFactory::from_descriptor("test", &descriptor, &memory) }.is_err());
    descriptor.processor.abi_version = sdk::AUDIO_PROCESSOR_ABI_VERSION;
    descriptor.processor.struct_size -= 1;
    // SAFETY: the descriptor and its parameters outlive the call.
    assert!(unsafe { NativeEffectFactory::from_descriptor("test", &descriptor, &memory) }.is_err());
    descriptor.processor.struct_size += 1;
    let create = descriptor.processor.create.take();
    // SAFETY: the descriptor and its parameters outlive the call.
    assert!(unsafe { NativeEffectFactory::from_descriptor("test", &descriptor, &memory) }.is_err());
    descriptor.processor.create = create;
    descriptor.parameter_count = 65;
    // SAFETY: the descriptor and its parameters outlive the call.
    assert!(unsafe { NativeEffectFactory::from_descriptor("test", &descriptor, &memory) }.is_err());
    descriptor.parameter_count = 4;
    descriptor.parameters = std::ptr::null();
    // SAFETY: the descriptor and its parameters outlive the call.
    assert!(unsafe { NativeEffectFactory::from_descriptor("test", &descriptor, &memory) }.is_err());
    descriptor.parameter_count = 3;
    descriptor.parameters = parameters.as_ptr().wrapping_byte_add(1);
    // SAFETY: three entries from one byte in stay inside the four parameters.
    assert!(unsafe { NativeEffectFactory::from_descriptor("test", &descriptor, &memory) }.is_err());
    descriptor.parameter_count = 4;
    descriptor.parameters = parameters.as_ptr();
    parameters[1].info.shape = 99;
    // SAFETY: the descriptor and its parameters outlive the call.
    assert!(unsafe { NativeEffectFactory::from_descriptor("test", &descriptor, &memory) }.is_err());
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    // SAFETY: every registration was rejected, so the context is still ours.
    unsafe { descriptor.processor.release_context.unwrap()(descriptor.processor.context) };
    let factory = factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeEffectFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    counts.create_fails.store(true, Ordering::Relaxed);
    assert!(
        factory
            .create(4, 1, 1_000, &acacia_audio_core::AudioMemory::default())
            .is_err()
    );
    assert_eq!(counts.created.load(Ordering::Relaxed), 1);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(factory.live_instances(), 0);
    counts.create_fails.store(false, Ordering::Relaxed);
    counts.setter_fails.store(true, Ordering::Relaxed);
    assert!(
        factory
            .create(4, 1, 1_000, &acacia_audio_core::AudioMemory::default())
            .is_err()
    );
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 2);
    assert_eq!(factory.live_instances(), 0);
    assert!(
        factory
            .create(0, 1, 1_000, &acacia_audio_core::AudioMemory::default())
            .is_err()
    );
    assert_eq!(counts.created.load(Ordering::Relaxed), 2);
    drop(factory);
    assert_eq!(counts.released.load(Ordering::Relaxed), 2);
}

#[test]
fn a_factory_can_create_independent_instances_on_different_threads() {
    let counts = Arc::new(Counters::default());
    let factory = factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeEffectFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let factory = factory.clone();
            std::thread::spawn(move || {
                let mut effect = factory
                    .create(4, 1, 1_000, &acacia_audio_core::AudioMemory::default())
                    .unwrap();
                let mut samples = [1.0; 4];
                effect.process(&mut samples, 4, 1, 1_000, None);
                assert_eq!(samples, [1.0; 4]);
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(factory.live_instances(), 0);
    assert_eq!(counts.created.load(Ordering::Relaxed), 4);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 4);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    drop(factory);
    assert_eq!(counts.released.load(Ordering::Relaxed), 1);
}

#[test]
fn creation_refuses_an_empty_or_oversized_format_before_calling_the_plugin() {
    let counts = Arc::new(Counters::default());
    let factory = factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeEffectFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    let memory = acacia_audio_core::AudioMemory::default();
    let largest = u32::MAX as usize;
    for (frames, channels, sample_rate) in [(0, 1, 1_000), (4, 0, 1_000), (4, 1, 0), (largest, largest, 1_000)] {
        assert!(
            factory.create(frames, channels, sample_rate, &memory).is_err(),
            "{frames} frames, {channels} channels, {sample_rate} Hz"
        );
    }
    assert_eq!(counts.created.load(Ordering::Relaxed), 0);
    assert_eq!(factory.fault_count(), 0);
}

#[test]
fn a_factory_is_in_use_while_an_instance_or_an_unowned_clone_lives() {
    let counts = Arc::new(Counters::default());
    let factory = factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            crate::processor::NativeEffectFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    assert!(!factory.in_use(1));
    let clone = factory.clone();
    assert!(factory.in_use(1));
    assert!(!factory.in_use(2));
    drop(clone);
    let effect = factory
        .create(4, 1, 1_000, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert!(factory.in_use(2));
    drop(effect);
    assert!(!factory.in_use(1));
}
