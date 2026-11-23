use crate::AudioEvents;
use crate::inspection::{
    AudioBuiltinParameterInspection, AudioEventInspection, AudioEventParameterInspection,
    AudioEventsInspection,
};
use acacia_audio_mixer::{event::parameter::BuiltinParameter, event::parameter::ParameterFlags};

impl AudioEvents {
    pub(crate) fn inspect_events(&self) -> AudioEventsInspection {
        let instances = self
            .instances
            .iter()
            .map(|(&id, instance)| AudioEventInspection {
                id,
                name: instance.definition.name.clone(),
                asset_reference: Some(instance.asset_reference().to_owned())
                    .filter(|name| !name.is_empty()),
                parent: instance.parent(),
                bus: instance.bus().to_owned(),
                state: instance.state(),
                volume: instance.volume(),
                playback_rate: instance.playback_rate(),
                paused: instance.paused(),
                released: instance.is_released(),
                timeline_position: instance.timeline_position(),
                voices: instance.voices.iter().map(|voice| voice.id).collect(),
                retiring_voices: instance.retiring.iter().map(|voice| voice.id).collect(),
                parameters: instance
                    .definition
                    .parameters
                    .iter()
                    .enumerate()
                    .map(|(index, definition)| AudioEventParameterInspection {
                        definition: definition.clone(),
                        value: if definition.flags.contains(ParameterFlags::GLOBAL) {
                            self.global_parameter(&definition.name).unwrap_or_default()
                        } else if definition.flags.contains(ParameterFlags::OWNER) {
                            self.owner_parameter(
                                super::AudioOwnerId(instance.concurrency_owner),
                                &definition.name,
                            )
                            .unwrap_or_default()
                        } else {
                            instance.local_parameter(index)
                        },
                    })
                    .collect(),
                builtins: BuiltinParameter::ALL
                    .iter()
                    .zip(instance.builtins)
                    .map(|(kind, value)| AudioBuiltinParameterInspection {
                        name: kind.name().to_owned(),
                        value,
                    })
                    .collect(),
                error: instance.error().map(str::to_owned),
            })
            .collect();
        let mut globals: Vec<_> = self
            .globals
            .values()
            .map(|global| AudioEventParameterInspection {
                definition: global.definition.clone(),
                value: global.value.read(&global.definition.kind),
            })
            .collect();
        globals.sort_by(|a, b| a.definition.name.cmp(&b.definition.name));
        AudioEventsInspection { instances, globals }
    }
}
