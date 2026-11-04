use std::sync::Arc;

use super::*;
use crate::{AudioConfig, AudioState};

fn automated(target: AutomationTarget) -> AudioEventDefinition {
    let mut definition = match target {
        AutomationTarget::LayerVolume { .. } | AutomationTarget::LayerPlaybackRate { .. } => {
            event(Instrument::Layered {
                layers: vec![layer("audio://clip")],
            })
        }
        _ => single(),
    };
    definition.parameters = vec![continuous("level", ParameterFlags::GLOBAL)];
    definition.automation =
        vec![Automation::new("level", target, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap()];
    definition
}

fn events() -> (
    AudioEvents,
    crossbeam_channel::Receiver<crate::AudioCommand>,
) {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let audio = AudioState::new(sender, &config);
    (AudioEvents::new(&audio, 8, 1).unwrap(), receiver)
}

#[test]
fn create_still_accepts_ungated_definitions() {
    let (mut runtime, _receiver) = events();
    runtime.create(Arc::new(single())).unwrap();
    let mut linear = automated(AutomationTarget::Volume);
    linear.automation[0].shape = CurveShape::Linear;
    runtime.create(Arc::new(linear)).unwrap();
    runtime
        .create(Arc::new(event(Instrument::Multi {
            clips: vec!["audio://clip".into()],
            selection: SelectionMode::Sequential,
            events: Vec::new(),
            sequence: None,
        })))
        .unwrap();
}
