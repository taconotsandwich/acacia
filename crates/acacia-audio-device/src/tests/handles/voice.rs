use super::*;
use crate::handles::AudioBus;
use acacia_audio_clock::AudioScheduledTime;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_midi::message::MidiMessage;
use acacia_audio_mixer::schema::output::AmbisonicOrder;
use acacia_audio_spatial::spatial::cone::AudioCone;
use acacia_audio_spatial::spatial::listeners::AudioListenerSelection;
use acacia_audio_spatial::spatial::occlusion::AudioOcclusion;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_audio_voice::voice::source::AudioPlaybackState;
use acacia_core::Quaternion;
use acacia_script_rs::script::{Start, Update, script};

const INACTIVE: &str = "voice is not active";

fn inactive<T: std::fmt::Debug>(result: Result<T, AudioError>) {
    match result {
        Err(AudioError::InvalidParameter { name: "voice", reason }) => assert_eq!(reason, INACTIVE),
        other => panic!("expected the inactive voice error, got {other:?}"),
    }
}

#[test]
fn a_script_controls_the_voice_it_plays() {
    let mut rig = Rig::new();
    let voice = rig.play();
    rig.render(64);
    rig.ctx(|ctx| {
        assert!(voice.is_valid(ctx));
        assert!(voice.is_playing(ctx));
        voice.set_volume(ctx, 0.5).unwrap();
        assert_eq!(voice.volume(ctx).unwrap(), 0.5);
        voice.set_playback_rate(ctx, 1.5).unwrap();
        assert_eq!(voice.playback_rate(ctx).unwrap(), 1.5);
        voice.set_pan(ctx, -0.25).unwrap();
        assert_eq!(voice.pan(ctx).unwrap(), -0.25);
        voice.set_reverb_level(ctx, 0.75).unwrap();
        assert_eq!(voice.reverb_level(ctx).unwrap(), 0.75);
        assert!(voice.looping(ctx).unwrap());
        voice.set_loop_region(ctx, Some(100..200)).unwrap();
        assert_eq!(voice.loop_region(ctx).unwrap(), Some(100..200));
        voice.set_looping(ctx, false).unwrap();
        assert!(!voice.looping(ctx).unwrap());
        let mask = AudioListenerSelection::default();
        voice.set_listeners(ctx, mask).unwrap();
        assert_eq!(voice.listeners(ctx).unwrap(), mask);
        voice.set_cone(ctx, Some(AudioCone::default())).unwrap();
        voice.set_occlusion(ctx, AudioOcclusion::default()).unwrap();
        voice
            .set_listener_occlusion(ctx, 0, Some(AudioOcclusion::default()))
            .unwrap();
        assert_eq!(
            voice.get_listener_occlusion(ctx, 0).unwrap(),
            Some(AudioOcclusion::default())
        );
        assert_eq!(voice.geometry_occlusion(ctx).unwrap(), None);
        assert_eq!(voice.mix_matrix(ctx).unwrap(), None);
        assert_eq!(voice.effect_count(ctx).unwrap(), 0);
        assert_eq!(voice.effect_latency_frames(ctx).unwrap(), 0);
        assert_eq!(voice.get_modulator(ctx, 0).unwrap(), None);
        assert!(voice.get_effect(ctx, 0).is_err());
        let hall = AudioMixer::get_bus_by_path(ctx, "Hall").unwrap();
        assert_eq!(voice.get_send_level(ctx, hall, AudioSendTap::PostFader).unwrap(), 0.0);
        voice.key_off(ctx).unwrap();
        voice.seek(ctx, 0.05).unwrap();
    });
    rig.render(64);
    rig.ctx(|ctx| voice.pause(ctx).unwrap());
    rig.render(64);
    rig.ctx(|ctx| {
        assert_eq!(voice.state(ctx).unwrap(), AudioPlaybackState::Paused);
        assert!(!voice.is_playing(ctx));
        assert!((voice.position(ctx).unwrap() - 0.05).abs() < 0.01);
        voice.resume(ctx).unwrap();
    });
    rig.render(64);
    rig.ctx(|ctx| assert!(voice.is_playing(ctx)));
}

#[test]
fn an_ended_voice_refuses_every_call() {
    let mut rig = Rig::new();
    let voice = rig.play();
    rig.render(64);
    rig.ctx(|ctx| voice.stop(ctx, AudioFade::IMMEDIATE).unwrap());
    rig.render(4_800);
    rig.ctx(|ctx| {
        assert_eq!(voice.state(ctx).unwrap(), AudioPlaybackState::Invalid);
        assert!(!voice.is_valid(ctx));
        assert!(!voice.is_playing(ctx));
        inactive(voice.stop(ctx, AudioFade::IMMEDIATE));
        inactive(voice.stop_at(ctx, AudioScheduledTime::DspSample(0), AudioFade::IMMEDIATE));
        inactive(voice.pause(ctx));
        inactive(voice.resume(ctx));
        inactive(voice.key_off(ctx));
        inactive(voice.set_volume(ctx, 1.0));
        inactive(voice.volume(ctx));
        inactive(voice.set_pan(ctx, 0.0));
        inactive(voice.pan(ctx));
        inactive(voice.set_playback_rate(ctx, 1.0));
        inactive(voice.looping(ctx));
        inactive(voice.effect_latency_frames(ctx));
        inactive(voice.granular_status(ctx));
        inactive(voice.send_midi(ctx, MidiMessage::new(&[0x90, 60, 100]).unwrap(), 0));
    });
}

#[test]
fn a_call_of_another_kind_of_source_is_refused() {
    let mut rig = Rig::new();
    let clip = rig.play();
    let tone = rig.ctx(|ctx| {
        ctx.resource_mut::<Audio>()
            .unwrap()
            .play_oscillator(AudioOscillatorOptions::default(), &AudioPlayOptions::default())
            .unwrap()
    });
    rig.render(64);
    rig.ctx(|ctx| {
        assert_eq!(tone.oscillator(ctx).unwrap(), AudioOscillatorOptions::default());
        let low = AudioOscillatorOptions {
            frequency: 110.0,
            ..Default::default()
        };
        tone.set_oscillator(ctx, low).unwrap();
        assert_eq!(tone.oscillator(ctx).unwrap(), low);
        tone.reset_oscillator_phase(ctx, 0.5).unwrap();
        assert!(clip.oscillator(ctx).is_err());
        assert!(clip.granular(ctx).is_err());
        assert!(clip.midi_sampler(ctx).is_err());
        assert!(clip.graph_replacement_state(ctx).is_err());
        assert_eq!(clip.ambisonic(ctx).unwrap(), None);
        assert!(clip.ambisonic_rotation(ctx).is_err());
        assert!(
            clip.rotate_soundfield(ctx, AmbisonicOrder::new(1).unwrap(), Quaternion::IDENTITY)
                .is_err()
        );
        clip.set_tempo(ctx, 0.5).unwrap();
        clip.set_transpose_semitones(ctx, 3.0).unwrap();
        assert_eq!(clip.tempo(ctx).unwrap(), 0.5);
        assert_eq!(clip.transpose_semitones(ctx).unwrap(), 3.0);
        assert_eq!(clip.time_stretch(ctx).unwrap().tempo, 0.5);
        clip.set_tape_speed(ctx, 0.5, AudioFade::IMMEDIATE).unwrap();
        assert_eq!(clip.tape_speed(ctx).unwrap(), 0.5);
    });
}

#[test]
fn a_world_without_audio_refuses_the_handle() {
    let mut rig = Rig::new();
    let voice = rig.play();
    without_audio(|ctx| {
        assert!(!voice.is_valid(ctx));
        assert!(matches!(
            voice.set_volume(ctx, 1.0),
            Err(AudioError::InvalidEvent(message)) if message == "Audio resource is not installed"
        ));
    });
}

/// Plays through the handle under the access the handle declares.
#[script(access(call_write(AudioVoice, AudioBus)))]
#[derive(Clone, Default)]
struct DeclaredVoiceScript {
    voice: Option<AudioVoice>,
}

impl Start for DeclaredVoiceScript {
    fn start(&mut self, ctx: &mut ScriptCtx<'_>) {
        let clip = AudioClip::buffered(Arc::from([0.5; 480]), 48_000, 1, 480, 0.01);
        let options = AudioPlayOptions {
            looping: true,
            ..Default::default()
        };
        self.voice = Some(ctx.resource_mut::<Audio>().unwrap().play(&clip, &options).unwrap());
    }
}

impl Update for DeclaredVoiceScript {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        let voice = self.voice.unwrap();
        voice.set_volume(ctx, 0.25).unwrap();
        AudioMixer::master_bus().set_volume(ctx, 0.5).unwrap();
    }
}

#[test]
fn a_declared_access_script_uses_the_handles() {
    let mut rig = Rig::new();
    rig.harness.attach(rig.node, DeclaredVoiceScript::default());
    rig.harness.update();
    rig.harness.update();
    let voice = rig
        .harness
        .script(rig.node, |script: &mut DeclaredVoiceScript, _| script.voice.unwrap());
    rig.ctx(|ctx| {
        assert_eq!(voice.volume(ctx).unwrap(), 0.25);
        assert_eq!(AudioMixer::master_bus().volume(ctx).unwrap(), 0.5);
    });
}
