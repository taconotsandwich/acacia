//! What the voice effects page plans from the fields typed into it.

use std::rc::Rc;
use std::sync::Arc;

use acacia_audio::AudioLiveEdit;
use acacia_audio_session_editor::live::LiveObservation;

use super::{INDEX, PARAMETER, SET, VALUE, VoiceRackPanel};
use crate::mixer::{LiveMixError, MixSource, set_mix_source, voice_add_builtin, voice_set_parameter};

const EVENT: &str = r#"type = "acacia.audio.audioevent"
name = "footstep"
bus = "Master"
priority = 128
max_instances = 4
stealing = "none"

[instrument]
type = "single"
clip = "project://assets/step.wav"
"#;

/// A game that is not playing, so nothing is registered.
struct NoGame;

impl MixSource for NoGame {
    fn update(&self) {}

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        None
    }

    fn send(&self, _edit: AudioLiveEdit) -> Result<(), LiveMixError> {
        Err(LiveMixError::Scripted("no game".to_string()))
    }

    fn refusal(&self) -> Option<String> {
        None
    }
}

#[test]
fn set_writes_the_typed_value_to_the_typed_effect() {
    set_mix_source(Rc::new(NoGame));
    let event = voice_add_builtin(EVENT, "Gain", "").unwrap();
    let mut panel = VoiceRackPanel::default();
    for (id, text) in [(INDEX, "0"), (PARAMETER, "gain_db"), (VALUE, "-6")] {
        panel.inputs.insert(id.to_string(), text.to_string());
    }
    let (label, text) = panel.plan(&event, SET).unwrap();
    assert_eq!(label, "Set gain_db of a voice effect");
    assert_eq!(text, voice_set_parameter(&event, 0, "gain_db", -6.0, None).unwrap());
    assert_ne!(text, event);
}
