//! Bus presets with assets: a preset waits for its impulse responses and
//! installs once they are ready, and fails if its bus's chain is replaced
//! or reordered while it waits.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_source_graph::MixerHost;
use acacia_core::AssetId;

const RATE: u32 = 48_000;

fn controls(effects: Vec<AudioEffectConfig>) -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        sample_rate: RATE,
        buses: vec![AudioBusConfig {
            name: "dry".into(),
            effects,
            ..Default::default()
        }],
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}

fn room() -> AudioPreset {
    AudioPreset {
        effects: vec![
            AudioEffectConfig::ConvolutionReverb {
                ir: "room".into(),
                mix: 1.0,
                gain_db: 0.0,
            }
            .into(),
        ],
        ..Default::default()
    }
}

fn impulse(samples: &[f32]) -> AudioClip {
    AudioClip::buffered(
        samples.into(),
        RATE,
        1,
        samples.len() as u64,
        samples.len() as f64 / f64::from(RATE),
    )
}

#[test]
fn a_preset_waits_for_its_impulse_then_installs_it() {
    let (mut mixer, receiver) = controls(Vec::new());
    let dry = mixer.find_bus("dry").unwrap();
    mixer.apply_preset(dry, &room()).unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    mixer.update_impulse_responses(|_| Ok(handle.clone()));
    assert_eq!(mixer.preset_load_state(dry), Some(&AudioEffectLoadState::Loading));
    assert!(mixer.effect_handle(dry, 0).is_none());
    assert!(receiver.is_empty());
    acacia_loader::engine::handle_set_loaded(&handle, impulse(&[0.5, 0.25]));
    mixer.update_impulse_responses(|_| panic!("the loading handle is retained"));
    assert_eq!(mixer.preset_load_state(dry), Some(&AudioEffectLoadState::Ready));
    let Ok(AudioCommand::SetBusPreset { bus, mut effects, .. }) = receiver.try_recv() else {
        panic!("the installed preset");
    };
    assert_eq!(bus, dry);
    assert!(receiver.is_empty());
    let installed = mixer.effect_handle(dry, 0).unwrap();
    assert_eq!(mixer.effect_kind(installed), Some(AudioEffectKind::ConvolutionReverb));
    assert_eq!(mixer.effect(installed).unwrap().load_state, AudioEffectLoadState::Ready);
    let effect = effects.slots_mut()[0].as_mut().expect("the prepared convolution");
    let mut signal = [1.0, 1.0, 0.0, 0.0];
    effect.processor.process(&mut signal, 2, 2, RATE, None);
    for (actual, expected) in signal.into_iter().zip([0.5, 0.5, 0.25, 0.25]) {
        assert!((actual - expected).abs() < 1e-5, "{signal:?}");
    }
}

/// Start the room preset on a bus of a gain and a pan, `change` the bus's
/// chain while the preset waits, then let its impulse load.
fn load_after(change: impl FnOnce(&mut AudioMixer<MixerHost>, AudioBusId)) {
    let (mut mixer, receiver) = controls(vec![
        AudioEffectConfig::Gain { gain_db: 0.0 },
        AudioEffectConfig::Pan { pan: 0.0 },
    ]);
    let dry = mixer.find_bus("dry").unwrap();
    mixer.apply_preset(dry, &room()).unwrap();
    change(&mut mixer, dry);
    let changed = receiver.try_recv().expect("the chain change");
    assert!(matches!(
        changed,
        AudioCommand::SetBusEffect { .. } | AudioCommand::MoveEffect { .. }
    ));
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, impulse(&[0.5]));
    mixer.update_impulse_responses(|_| Ok(handle.clone()));
    assert!(
        matches!(
            mixer.preset_load_state(dry),
            Some(AudioEffectLoadState::Failed(message))
                if message.contains("preset target changed while assets were loading")
        ),
        "{:?}",
        mixer.preset_load_state(dry)
    );
    assert!(receiver.is_empty(), "the preset must not replace the changed chain");
    let first = mixer.effect_handle(dry, 0).unwrap();
    assert_ne!(mixer.effect_kind(first), Some(AudioEffectKind::ConvolutionReverb));
}

#[test]
fn a_preset_still_loading_fails_when_its_bus_effect_is_replaced() {
    load_after(|mixer, bus| {
        mixer
            .set_effect(bus, 0, Some(&AudioEffectConfig::Gain { gain_db: -6.0 }))
            .unwrap();
    });
}

#[test]
fn a_preset_still_loading_fails_when_its_bus_chain_is_reordered() {
    load_after(|mixer, bus| {
        let pan = mixer.effect_handle(bus, 1).unwrap();
        mixer.move_effect(pan, 0).unwrap();
    });
}
