//! A script reads an installed modulator's definition from what owns it.

use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_audio_mixer_control::preset::PresetPlayOptions;
use acacia_audio_voice::voice::preset::AudioPreset;

fn lfo() -> AudioModulator {
    AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Triangle,
        frequency_hz: 2.0,
        min: 0.5,
        max: 1.0,
        phase: 0.25,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

fn envelope() -> AudioModulator {
    AudioModulator::Ahdsr {
        attack_seconds: 0.01,
        hold_seconds: 0.0,
        decay_seconds: 0.1,
        sustain: 0.5,
        release_seconds: 0.2,
        target: AudioModulationTarget::Pan,
        combination: AudioModulationCombination::Add,
    }
}

fn random() -> AudioModulator {
    AudioModulator::Random {
        min: 0.25,
        max: 0.75,
        rate_hz: 0.0,
        seed: 7,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Replace,
    }
}

#[test]
fn a_script_reads_the_definition_each_owner_installed_until_it_is_gone() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/tone", 48_000);
    let mut authored = single_event("sfx", "clips/tone");
    authored.modulators = vec![lfo()];
    let event = rig.register_event("events/sfx", authored);
    rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event).unwrap();
        let instance = Audio::create_event(ctx, &asset).unwrap();
        let on_event = instance.get_modulator(ctx, 0).unwrap().expect("authored modulator");
        assert_eq!(on_event.definition(ctx).unwrap(), lfo());

        let clip = AudioClip::buffered(Arc::from([0.25; 128]), 48_000, 1, 128, 128.0 / 48_000.0);
        let (voice, on_voice) = {
            let mut audio = ctx.resource_mut::<Audio>().unwrap();
            let state = AudioState::of_mut(&mut audio);
            let options = PresetPlayOptions {
                options: AudioPlayOptions::default(),
                preset: Some(AudioPreset {
                    modulators: vec![Some(envelope())],
                    ..Default::default()
                }),
            };
            let voice = state.play(&clip, &options).unwrap();
            (
                voice,
                state.modulator_handle(voice, 0).unwrap().expect("preset modulator"),
            )
        };
        assert_eq!(on_voice.definition(ctx).unwrap(), envelope());

        let on_bus = ctx
            .resource_mut::<AudioMixer>()
            .unwrap()
            .set_modulator(AudioBusId::MASTER, 0, Some(random()))
            .unwrap()
            .expect("bus modulator");
        assert_eq!(on_bus.definition(ctx).unwrap(), random());

        {
            let mut audio = ctx.resource_mut::<Audio>().unwrap();
            AudioState::of_mut(&mut audio)
                .apply_preset(voice, &AudioPreset::default())
                .unwrap();
        }
        assert!(on_voice.definition(ctx).is_err());
        ctx.resource_mut::<AudioMixer>()
            .unwrap()
            .set_modulator(AudioBusId::MASTER, 0, None)
            .unwrap();
        assert!(on_bus.definition(ctx).is_err());
        assert_eq!(on_event.definition(ctx).unwrap(), lfo());
        instance.release(ctx).unwrap();
        assert!(on_event.definition(ctx).is_err());
    });
}

#[test]
fn a_definition_needs_the_resource_of_its_owner() {
    let mut rig = ScriptEventRig::new();
    let handles = rig.harness.ctx(rig.node, |ctx| {
        let on_bus = ctx
            .resource_mut::<AudioMixer>()
            .unwrap()
            .set_modulator(AudioBusId::MASTER, 0, Some(random()))
            .unwrap()
            .expect("bus modulator");
        let mut audio = ctx.resource_mut::<Audio>().unwrap();
        let state = AudioState::of_mut(&mut audio);
        let options = PresetPlayOptions {
            options: AudioPlayOptions::default(),
            preset: Some(AudioPreset {
                modulators: vec![Some(envelope())],
                ..Default::default()
            }),
        };
        let clip = AudioClip::buffered(Arc::from([0.25; 128]), 48_000, 1, 128, 128.0 / 48_000.0);
        let voice = state.play(&clip, &options).unwrap();
        [
            on_bus,
            state.modulator_handle(voice, 0).unwrap().expect("preset modulator"),
        ]
    });
    let mut bare = ScriptHarness::new();
    let node = bare.spawn();
    bare.ctx(node, |ctx| {
        let [on_bus, on_voice] = handles;
        assert!(matches!(
            on_bus.definition(ctx),
            Err(AudioError::InvalidBus(message)) if message == "AudioMixer resource is not installed"
        ));
        assert!(matches!(
            on_voice.definition(ctx),
            Err(AudioError::InvalidEvent(message)) if message == "Audio resource is not installed"
        ));
    });
}
