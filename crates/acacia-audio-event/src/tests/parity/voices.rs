//! Voices the way Wwise manages them: a sound under its volume threshold goes
//! virtual, and its virtual voice behavior says how it comes back.

use super::*;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::{event::virtual_behavior::VirtualBehavior, event::virtual_behavior::VirtualSettings};

const RIVER_FRAMES: usize = 48_000;

/// Frame `n` of the river holds `(n + 1) / RIVER_FRAMES`, so a sample says
/// where in the clip it plays.
fn river(h: &mut Harness) -> Arc<AudioEventDefinition> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(
            (1..=RIVER_FRAMES)
                .map(|frame| frame as f32 / RIVER_FRAMES as f32)
                .collect::<Vec<_>>()
                .into(),
            48_000,
            1,
            RIVER_FRAMES as u64,
            1.0,
        ),
    );
    h.clips.insert("river".into(), handle);
    let mut data = named("river", Instrument::Single { clip: "river".into() });
    // An RTPC on the volume, as distance would drive it.
    data.parameters = vec![continuous("fade", AudioEventParameterFlags::empty())];
    data.automation = vec![Automation::new("fade", AutomationTarget::Volume, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap()];
    data.timeline.virtualization = VirtualSettings {
        behavior: VirtualBehavior::PlayFromElapsed,
        volume_threshold_db: Some(-30.0),
    };
    Arc::new(data)
}

/// What the river renders on frame `frame` of the clock at full volume.
fn at(frame: usize) -> f32 {
    gain((frame + 1) as f32 / RIVER_FRAMES as f32)
}

/// A frame of the river is about 1.5e-5, so this tells neighbouring frames
/// apart.
fn exact(output: &[f32], from: usize) {
    for (offset, sample) in output.iter().step_by(2).enumerate() {
        let expected = at(from + offset);
        assert!(
            (sample - expected).abs() < 2e-6,
            "frame {}: {sample} != {expected}",
            from + offset
        );
    }
}

#[test]
fn a_sound_under_its_volume_threshold_goes_virtual_and_comes_back_from_its_elapsed_time() {
    let mut h = Harness::new(256);
    let river = river(&mut h);
    let id = begin(&mut h, river);
    frame(&mut h);
    let monitor = h.events.instance(id).unwrap().voices[0].monitor.clone();
    let heard = play(&mut h, 4_800, 256);
    exact(&heard, 0);

    // The RTPC takes the river to -40 dB, under its -30 dB threshold, so its
    // voice goes virtual and renders nothing while the event plays on.
    h.events.set_parameter(id, "fade", 0.01).unwrap();
    frame(&mut h);
    let away = play(&mut h, 4_800, 256);
    assert_eq!(monitor.read().state, AudioRenderState::Virtualized);
    assert_eq!(h.events.state(id), EventState::Playing);
    assert!(away[away.len() - 512..].iter().all(|sample| *sample == 0.0));

    // Back over the threshold it plays from where the clock has got to, not
    // from the start, and enters behind a ramp rather than a step.
    h.events.set_parameter(id, "fade", 1.0).unwrap();
    frame(&mut h);
    let back = play(&mut h, 4_800, 256);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    let entered = back
        .iter()
        .step_by(2)
        .position(|sample| *sample != 0.0)
        .expect("the river returns");
    assert!(back[entered * 2] < at(9_600 + entered) * 0.5, "a ramp");
    exact(&back[back.len() - 512..], 14_400 - 256);
}
