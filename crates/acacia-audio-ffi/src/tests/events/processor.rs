use crate::device::effects::acacia_audio_effect_remove;
use crate::device::effects::acacia_audio_effect_set_param;
use crate::device::effects::parameters::param;
use crate::device::global::acacia_audio_set_default_spatializer;
use crate::device::processors::acacia_audio_bus_add_processor;
use crate::device::processors::acacia_audio_processor_find;
use crate::device::processors::acacia_audio_processor_get_at;
use crate::device::processors::acacia_audio_processor_get_count;
use crate::device::processors::acacia_audio_processor_get_info;
use crate::device::processors::acacia_audio_processor_get_name;
use crate::device::processors::acacia_audio_processor_register_effect;
use crate::device::processors::acacia_audio_processor_register_spatializer;
use crate::device::processors::acacia_audio_processor_unregister;
use crate::device::processors::acacia_audio_voice_add_processor;
use crate::device::processors::parameters::acacia_audio_processor_get_param_data_default;
use crate::device::processors::parameters::acacia_audio_processor_get_param_info;
use crate::device::processors::parameters::acacia_audio_processor_get_param_name;
use crate::ffi_types::FfiAudioEffectParameterInfo;
use crate::ffi_types::{FfiAudioEffectHandle, FfiAudioProcessorInfo};
use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::processor::AudioProcessors;
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_plugin_api as sdk;
use acacia_benchmark_support::audio_processor_fixture::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::{Arc, atomic::Ordering};

const BLANK_INFO: FfiAudioProcessorInfo = FfiAudioProcessorInfo {
    id: u64::MAX,
    faults: u64::MAX,
    live_instances: u64::MAX,
    kind: u32::MAX,
    parameter_count: u32::MAX,
};

const BLANK_PARAM: FfiAudioEffectParameterInfo = FfiAudioEffectParameterInfo {
    shape: u32::MAX,
    float_min: 0.0,
    float_max: 0.0,
    float_default: 0.0,
    int_min: 0,
    int_max: 0,
    int_default: 0,
    data_max_bytes: 0,
    bool_default: 0,
};

fn info(id: u64) -> FfiAudioProcessorInfo {
    let mut info = BLANK_INFO;
    assert_eq!(
        acacia_audio_processor_get_info(id, Out::from(&mut info)),
        StatusCode::Ok
    );
    info
}

fn register_effect(name: &[u8], descriptor: &sdk::FfiAudioEffectDescriptor, out: Out<'_, u64>) -> StatusCode {
    // SAFETY: `name` holds `name.len()` readable bytes, and the fixture
    // descriptor and its callbacks follow the SDK contract.
    unsafe { acacia_audio_processor_register_effect(name.as_ptr(), name.len() as i32, Some(descriptor), out) }
}

fn register_spatializer(name: &[u8], descriptor: &sdk::FfiAudioSpatializerDescriptor, out: Out<'_, u64>) -> StatusCode {
    // SAFETY: `name` holds `name.len()` readable bytes, and the fixture
    // descriptor and its callbacks follow the SDK contract.
    unsafe { acacia_audio_processor_register_spatializer(name.as_ptr(), name.len() as i32, Some(descriptor), out) }
}

fn param_name(id: u64, bytes: &mut [u8], capacity: i32) -> i32 {
    assert!(capacity as usize <= bytes.len());
    // SAFETY: `bytes` is writable for `capacity` bytes.
    unsafe { acacia_audio_processor_get_param_name(id, 0, bytes.as_mut_ptr(), capacity) }
}

fn data_default(id: u64, index: u32, bytes: &mut [u8], capacity: i32) -> i32 {
    assert!(capacity <= 0 || capacity as usize <= bytes.len());
    // SAFETY: `bytes` is writable for `capacity` bytes.
    unsafe { acacia_audio_processor_get_param_data_default(id, index, bytes.as_mut_ptr(), capacity) }
}

fn find(name: &[u8], out: &mut u64) -> i32 {
    // SAFETY: `name` holds `name.len()` readable bytes.
    unsafe { acacia_audio_processor_find(name.as_ptr(), name.len() as i32, Out::from(out)) }
}

fn set_default_spatializer(name: &[u8]) -> StatusCode {
    // SAFETY: `name` holds `name.len()` readable bytes.
    unsafe { acacia_audio_set_default_spatializer(name.as_ptr(), name.len() as i32) }
}

#[test]
fn registration_ffi_copies_metadata_and_rejects_without_transferring_context() {
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut world = World::new();
    world.insert_resource(AudioState::new(sender, &config).into_audio());
    let processors = AudioState::of(&world.resource::<Audio>()).processors().unwrap().clone();
    world.insert_resource(processors);
    let counts = Arc::new(Counters::default());
    let mut parameters = parameters();
    let mut descriptor = descriptor(&counts, &parameters);
    let memory = AudioState::of(&world.resource::<Audio>()).memory();
    enter_world(&mut world, |_| {
        let mut id = 999;
        assert_eq!(
            register_effect(b"gain", &descriptor, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_processor_get_count(), 0);
        descriptor.processor.abi_version += 1;
        assert_eq!(
            register_effect(b"gain", &descriptor, Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(id, 999);
        descriptor.processor.abi_version -= 1;
        let retained = memory.usage(None).reserved_bytes;
        memory.set_limit(None, retained).unwrap();
        assert_eq!(
            register_effect(b"gain", &descriptor, Out::from(&mut id)),
            StatusCode::PoolFull
        );
        assert_eq!(id, 999);
        assert_eq!(acacia_audio_processor_get_count(), 0);
        assert_eq!(counts.released.load(Ordering::Relaxed), 0);
        assert_eq!(memory.usage(None).reserved_bytes, retained);
        memory.set_limit(None, u64::MAX).unwrap();
        assert_eq!(
            register_effect(b"gain", &descriptor, Out::from(&mut id)),
            StatusCode::Ok
        );
        let mut duplicate = 999;
        assert_eq!(
            register_effect(b"gain", &descriptor, Out::from(&mut duplicate)),
            StatusCode::InvalidArgument
        );
        assert_eq!(duplicate, 999);
        assert_eq!(counts.released.load(Ordering::Relaxed), 0);
        parameters[0].info.float_default = 99.0;
        parameters[0].name = b"gone".as_ptr();
        let mut parameter = BLANK_PARAM;
        assert_eq!(
            acacia_audio_processor_get_param_info(id, 0, Out::from(&mut parameter)),
            StatusCode::Ok
        );
        assert_eq!(parameter.float_default, 1.0);
        let mut bytes = [99; 8];
        assert_eq!(param_name(id, &mut bytes, 3), 4);
        assert_eq!(bytes, [99; 8]);
        assert_eq!(param_name(id, &mut bytes, 8), 4);
        assert_eq!(&bytes[..4], b"gain");
        assert_eq!(data_default(id, 3, &mut bytes, 0), 1);
        assert_eq!(&bytes[..4], b"gain");
        assert_eq!(data_default(id, 3, &mut bytes, 8), 1);
        assert_eq!(bytes[0], 1);
        assert_eq!(data_default(id, 0, &mut bytes, 8), -1);
        assert_eq!(data_default(id, 3, &mut bytes, -1), -1);
        assert_eq!(bytes[0], 1);
        assert_eq!(info(id).parameter_count, 4);
        let mut indexed = info(id);
        assert_eq!(
            acacia_audio_processor_get_at(0, Out::from(&mut indexed)),
            StatusCode::Ok
        );
        assert_eq!(indexed.id, id);
        assert_eq!(
            acacia_audio_processor_get_at(1, Out::from(&mut indexed)),
            StatusCode::InvalidArgument
        );
        assert_eq!(indexed.id, id);
        let mut found = 999;
        assert_eq!(find(b"gone", &mut found), 0);
        assert_eq!(found, 999);
        assert_eq!(find(b"gain", &mut found), 1);
        assert_eq!(found, id);
        // SAFETY: `bytes` is writable for 8 bytes.
        let length = unsafe { acacia_audio_processor_get_name(id, bytes.as_mut_ptr(), 8) };
        assert_eq!(length, 4);
        assert_eq!(&bytes[..4], b"gain");
        assert_eq!(acacia_audio_processor_unregister(id), StatusCode::Ok);
        assert_eq!(counts.released.load(Ordering::Relaxed), 1);
        assert_eq!(acacia_audio_processor_get_count(), 0);
        assert_eq!(acacia_audio_processor_unregister(id), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_processor_get_info(id, Out::from(&mut indexed)),
            StatusCode::InvalidArgument
        );
        assert_eq!(indexed.id, id);
    })
    .expect("no world is bound");
}

fn add(on_voice: bool, voice: u32, id: u64, out: Out<'_, FfiAudioEffectHandle>) -> StatusCode {
    if on_voice {
        acacia_audio_voice_add_processor(voice, id, out)
    } else {
        acacia_audio_bus_add_processor(0, id, out)
    }
}

#[test]
fn registered_processors_render_on_bus_and_voice_after_unregister_and_release_off_render() {
    for on_voice in [false, true] {
        let config = AudioMixerSettings {
            sample_rate: 1_000,
            buffer_size: 4,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let mut audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let clip = AudioClip::buffered(Arc::from([1.0; 8]), 1_000, 2, 4, 0.004);
        let voice = audio
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        let mut render = |output: &mut [f32; 8]| {
            for command in receiver.try_iter() {
                engine.apply_command(command).unwrap();
            }
            engine.render(output, 4, 2, 1_000);
            engine.advance_clock(4);
        };
        let mut baseline = [0.0; 8];
        render(&mut baseline);
        let mut world = World::new();
        world.insert_resource(audio.into_audio());
        world.insert_resource(mixer);
        let processors = AudioState::of(&world.resource::<Audio>()).processors().unwrap().clone();
        world.insert_resource(processors);
        let counts = Arc::new(Counters::default());
        let parameters = parameters();
        let descriptor = descriptor(&counts, &parameters);
        enter_world(&mut world, |_| {
            let mut id = 0;
            assert_eq!(
                register_effect(b"gain", &descriptor, Out::from(&mut id)),
                StatusCode::Ok
            );
            let mut handle = FfiAudioEffectHandle {
                generation: 999,
                target_id: 999,
                slot: 999,
                target_kind: 99,
            };
            counts.create_fails.store(true, Ordering::Relaxed);
            assert_eq!(
                add(on_voice, voice.raw(), id, Out::from(&mut handle)),
                StatusCode::InvalidArgument
            );
            assert_eq!(handle.generation, 999);
            assert_eq!(info(id).live_instances, 0);
            assert_eq!(info(id).faults, 1);
            counts.create_fails.store(false, Ordering::Relaxed);
            assert_eq!(add(on_voice, voice.raw(), id, Out::null()), StatusCode::InvalidArgument);
            assert_eq!(counts.created.load(Ordering::Relaxed), 1);
            assert_eq!(add(on_voice, voice.raw(), id, Out::from(&mut handle)), StatusCode::Ok);
            assert_eq!(info(id).live_instances, 1);
            assert_eq!(
                acacia_audio_effect_set_param(
                    handle,
                    param(acacia_audio_effects::effects::AudioEffectKind::Custom, 0),
                    2.0
                ),
                StatusCode::Ok
            );
            assert_eq!(acacia_audio_processor_unregister(id), StatusCode::Ok);
            assert_eq!(
                add(on_voice, voice.raw(), id, Out::from(&mut handle)),
                StatusCode::InvalidArgument
            );
            assert_eq!(counts.released.load(Ordering::Relaxed), 0);
            let mut output = [0.0; 8];
            let operations = measure_memory_operations(|| render(&mut output));
            assert_eq!(operations.allocations, 0);
            assert_eq!(operations.deallocations, 0);
            assert_eq!(output, baseline.map(|sample| sample * 2.0));
            assert_eq!(acacia_audio_effect_remove(handle), StatusCode::Ok);
            let operations = measure_memory_operations(|| render(&mut output));
            assert_eq!(operations.allocations, 0);
            assert_eq!(operations.deallocations, 0);
            assert_eq!(output, baseline);
            assert_eq!(counts.destroyed.load(Ordering::Relaxed), 1);
            assert_eq!(counts.released.load(Ordering::Relaxed), 0);
        })
        .expect("no world is bound");
        engine.drain_reclaims();
        assert_eq!(counts.destroyed.load(Ordering::Relaxed), 2);
        assert_eq!(counts.released.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn spatial_registration_ffi_requires_resources_and_exports_the_registered_kind() {
    let counts = Arc::new(Counters::default());
    let descriptor = spatial_descriptor(&counts);
    let mut world = World::new();
    world.insert_resource(AudioProcessors::new(&acacia_audio_core::AudioMemory::default()).unwrap());
    let mut id = 999;
    enter_world(&mut world, |_| {
        assert_eq!(
            register_spatializer(b"native", &descriptor, Out::from(&mut id)),
            StatusCode::InternalError
        );
    })
    .expect("no world is bound");
    assert_eq!(id, 999);
    assert_eq!(counts.released.load(Ordering::Relaxed), 0);
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    world.insert_resource(AudioState::new(sender, &config).into_audio());
    enter_world(&mut world, |_| {
        assert_eq!(
            register_spatializer(b"native", &descriptor, Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_eq!(info(id).kind, 1);
        assert_eq!(info(id).parameter_count, 0);
        assert_eq!(set_default_spatializer(b"native"), StatusCode::Ok);
        let mut parameter = BLANK_PARAM;
        assert_eq!(
            acacia_audio_processor_get_param_info(id, 0, Out::from(&mut parameter)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_processor_unregister(id), StatusCode::Ok);
        assert_eq!(counts.released.load(Ordering::Relaxed), 1);
        assert_eq!(set_default_spatializer(b"native"), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn unregister_releases_foreign_context_after_resource_guards_are_gone() {
    use std::sync::atomic::AtomicI32;
    unsafe extern "C" fn release(context: *mut u8) {
        // SAFETY: the context is the boxed counter installed below, released once.
        let count = unsafe { Box::from_raw(context.cast::<Arc<AtomicI32>>()) };
        // Reentering a registry read would panic if the write guard were live.
        count.store(acacia_audio_processor_get_count(), Ordering::Relaxed);
    }
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut world = World::new();
    world.insert_resource(AudioState::new(sender, &config).into_audio());
    let processors = AudioState::of(&world.resource::<Audio>()).processors().unwrap().clone();
    world.insert_resource(processors);
    let counts = Arc::new(Counters::default());
    let mut descriptor = descriptor(&counts, &[]);
    // SAFETY: the fixture context was never registered, so it is still ours.
    unsafe { descriptor.processor.release_context.unwrap()(descriptor.processor.context) };
    let observed = Arc::new(AtomicI32::new(-99));
    // No instance is created: the factory callbacks never touch this context.
    descriptor.processor.context = Box::into_raw(Box::new(observed.clone())).cast();
    descriptor.processor.release_context = Some(release);
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(
            register_effect(b"probe", &descriptor, Out::from(&mut id)),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_processor_unregister(id), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(observed.load(Ordering::Relaxed), 0);
}
