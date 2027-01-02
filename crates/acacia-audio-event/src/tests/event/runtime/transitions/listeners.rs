use super::*;
use acacia_audio_spatial::{spatial::listeners::AudioListenerBlend, spatial::listeners::AudioListenerSelection};
use acacia_core::Vector3;

use acacia_audio_mixer::state::options::AudioPlacement;

#[test]
fn listener_changes_reach_both_sides_of_an_active_crossfade() {
    for layered in [false, true] {
        let mut h = Harness::new(32);
        h.audio
            .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("panning")))
            .unwrap();
        let id = begin(&mut h, with_transition(layered));
        h.events
            .set_placement(id, AudioPlacement::At3D(Vector3::UNIT_X))
            .unwrap();
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        h.render(24_048 - 16);
        h.tick();
        let count = if layered { 2 } else { 1 };
        assert_eq!(h.events.instance(id).unwrap().retiring.len(), count);
        let selection = AudioListenerSelection::default()
            .with_mask(0)
            .with_blend(AudioListenerBlend::Nearest);
        h.events.set_listeners(id, Some(selection)).unwrap();
        h.tick();
        assert_eq!(h.render(1), [0.0, 0.0]);
        assert_eq!(h.engine.active_voices.len(), count * 2);
        assert!(h.engine.active_voices.iter().all(|voice| voice.listeners == selection));
        assert!(h.events.instance(id).unwrap().error().is_none());
    }
}
