use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::audio_processor_fixture as fixture;
use std::sync::atomic::Ordering;

fn stereo(h: &mut Harness<DeviceHost>) -> [f32; 8] {
    h.drain();
    let mut output = [0.0; 8];
    h.engine.render(&mut output, 4, 2, 1_000);
    h.engine.advance_clock(4);
    output
}

#[test]
fn foreign_effects_use_snapshots_bypass_and_deferred_reclamation() {
    let (mut h, _audio) = harness(AudioSpeakerLayout::stereo());
    let baseline = stereo(&mut h);
    assert!(baseline.iter().any(|sample| *sample != 0.0));
    for _ in 0..16 {
        let counters = Arc::new(fixture::Counters::default());
        let factory = fixture::factory(&counters, |name, descriptor| {
            // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
            unsafe {
                acacia_audio_dsp::processor::NativeEffectFactory::from_descriptor(
                    name,
                    descriptor,
                    &acacia_audio_core::AudioMemory::default(),
                )
            }
        });
        let handle = h.mixer.add_native_effect(MASTER, &factory).unwrap();
        drop(factory);
        let operations = measure_memory_operations(|| {
            assert_eq!(stereo(&mut h), baseline);
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        h.mixer.set_effect_param(handle, 3, &[2][..]).unwrap();
        h.mixer.register_snapshot(&override_gain(0.5)).unwrap();
        h.mixer.activate_snapshot("override", AudioFade::IMMEDIATE).unwrap();
        h.mixer.update_snapshots().unwrap();
        let operations = measure_memory_operations(|| {
            assert_eq!(stereo(&mut h), baseline);
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        h.engine.drain_reclaims();
        h.mixer.set_effect_bypass(handle, true).unwrap();
        assert_eq!(stereo(&mut h), baseline);
        h.mixer.deactivate_snapshot("override", AudioFade::IMMEDIATE).unwrap();
        h.mixer.update_snapshots().unwrap();
        h.mixer.set_effect_bypass(handle, false).unwrap();
        assert_eq!(stereo(&mut h), baseline.map(|sample| sample * 2.0));
        h.mixer.remove_effect(handle).unwrap();
        let operations = measure_memory_operations(|| {
            assert_eq!(stereo(&mut h), baseline);
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        assert_eq!(counters.destroyed.load(Ordering::Relaxed), 0);
        assert_eq!(counters.released.load(Ordering::Relaxed), 0);
        h.engine.drain_reclaims();
        assert_eq!(counters.destroyed.load(Ordering::Relaxed), 1);
        assert_eq!(counters.released.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn native_creation_errors_do_not_install_bus_or_voice_slots() {
    let (mut h, mut audio) = harness(AudioSpeakerLayout::stereo());
    let counts = Arc::new(fixture::Counters::default());
    let factory = fixture::factory(&counts, |name, descriptor| {
        // SAFETY: the shared fixture owns valid SDK descriptors and callbacks.
        unsafe {
            acacia_audio_dsp::processor::NativeEffectFactory::from_descriptor(
                name,
                descriptor,
                &acacia_audio_core::AudioMemory::default(),
            )
        }
    });
    counts.create_fails.store(true, Ordering::Relaxed);
    assert!(h.mixer.add_native_effect(MASTER, &factory).is_err());
    assert_eq!(h.mixer.effect_count(MASTER).unwrap(), 0);
    let clip = AudioClip::buffered(Arc::from([1.0; 4]), 1_000, 1, 4, 0.004);
    let voice = audio
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(audio.add_native_effect(voice, &factory).is_err());
    assert_eq!(audio.effect_count(voice).unwrap(), 0);
    assert_eq!(factory.live_instances(), 0);
    assert_eq!(counts.created.load(Ordering::Relaxed), 2);
    assert_eq!(counts.destroyed.load(Ordering::Relaxed), 2);
    counts.create_fails.store(false, Ordering::Relaxed);
    let effect = audio.add_native_effect(voice, &factory).unwrap();
    audio.set_effect_param(effect, 0, 2.0).unwrap();
    let operations = measure_memory_operations(|| {
        stereo(&mut h);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    audio.remove_effect(effect).unwrap();
    let operations = measure_memory_operations(|| {
        stereo(&mut h);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(factory.live_instances(), 1);
    h.engine.drain_reclaims();
    assert_eq!(factory.live_instances(), 0);
}
