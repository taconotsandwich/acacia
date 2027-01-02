use crate::automation::AutomationTargetEventInternal;
use crate::command::EventCommandInternal as _;
use crate::instrument::InstrumentInternal as _;
use crate::transition::TransitionDestinationInternal as _;
use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::Validate;
use acacia_audio_spatial::AudioSpatializer;
use acacia_audio_voice::voice::modulation::ModulatorInternal as _;
use acacia_binary::{Value, binary_value};
use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::Arc;

use crate::instrument::{EventLayer, Instrument};
use crate::timeline::Timeline;
use crate::transition::EventTransition;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::error::AudioError;
use acacia_audio_core::validation::nested_field;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::{event::parameter::AudioEventParameterInfo, event::parameter::BuiltinParameter};

/// Which playing instance yields when an event is at `max_instances`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StealingMode {
    Oldest,
    Quietest,
    None,
}

/// What an event document authors. `AudioEvent` is the loaded asset around it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioEventDefinition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listeners: Option<acacia_audio_spatial::spatial::listeners::AudioListenerSelection>,
    /// Initial independent tempo and transposition; nested quality is selected
    /// by the leaf event. Layered/scatterer scheduling stays on the DSP clock.
    #[serde(default)]
    pub time_stretch: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub concurrency: Vec<String>,
    #[serde(default)]
    pub spatializer: Option<AudioSpatializer>,
    pub name: String,
    pub bus: String,
    pub priority: acacia_audio_core::AudioPriority,
    pub max_instances: u8,
    pub stealing: StealingMode,
    #[serde(deserialize_with = "deserialize_instrument")]
    pub instrument: Instrument,
    #[serde(default)]
    pub parameters: Vec<AudioEventParameterInfo>,
    #[serde(default)]
    pub automation: Vec<Automation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modulators: Vec<acacia_audio_voice::voice::modulation::AudioModulator>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<acacia_audio_voice::voice::routing::VoiceSend>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<acacia_audio_voice::voice::preset::AudioEffectPreset>,
    #[serde(default)]
    pub timeline: Timeline,
    #[serde(default)]
    pub fade_in: AudioFade,
    #[serde(default)]
    pub fade_out: AudioFade,
}

/// Every asset reference of a definition, in one fixed order. Expanded for
/// shared and exclusive access so that readers and importers cannot disagree.
macro_rules! walk_asset_references {
    (
        $definition:expr,
        $iter:ident,
        $event:ident,
        $children:ident,
        $reference:expr,
        $keep_ir:expr $(, $mutable:tt)?
    ) => {{
        let AudioEventDefinition {
            instrument,
            timeline,
            effects,
            ..
        } = $definition;
        let mut single = None;
        let mut clips: & $($mutable)? [String] = & $($mutable)? [];
        let mut events: & $($mutable)? [String] = & $($mutable)? [];
        let mut layers: & $($mutable)? [EventLayer] = & $($mutable)? [];
        let mut children = Vec::new();
        match instrument {
            Instrument::Command { command } => single = command.$event(),
            Instrument::Snapshot { snapshot, .. } => single = Some($reference(snapshot)),
            Instrument::Nested { event, .. } => single = Some($reference(event)),
            Instrument::Layered { layers: all } => layers = all,
            Instrument::Single { clip } => single = Some($reference(clip)),
            Instrument::Multi {
                clips: all,
                events: named,
                ..
            } => {
                clips = all;
                events = named;
            }
            Instrument::Scatterer { clips: all, .. } => clips = all,
            Instrument::Programmer { .. } => {}
            Instrument::Switch(switch) => children = switch.$children(),
            Instrument::Playlist(playlist) => children = playlist.$children(),
            Instrument::MusicSwitch(music_switch) => children = music_switch.$children(),
            Instrument::Dialogue(dialogue) => children = dialogue.$children(),
        }
        single
            .into_iter()
            .chain(clips.$iter().map($reference))
            .chain(events.$iter().map($reference))
            .chain(layers.$iter().map(|layer| {
                let EventLayer { clip, event, .. } = layer;
                match event {
                    Some(event) => $reference(event),
                    None => $reference(clip),
                }
            }))
            .chain(children)
            .chain(timeline.stingers.$children())
            .chain(
                timeline
                    .actions
                    .$iter()
                    .filter_map(|action| action.command.$event()),
            )
            .chain(
                timeline
                    .transitions
                    .$iter()
                    .flat_map(|transition| {
                        let EventTransition {
                            instrument,
                            destination,
                            ..
                        } = transition;
                        instrument
                            .$iter()
                            .map(|instrument| $reference(& $($mutable)? instrument.clip))
                            .chain(destination.$event())
                    }),
            )
            .chain(
                effects
                    .$iter()
                    .filter_map(|effect| match & $($mutable)? effect.effect {
                        #[cfg(feature = "convolution")]
                        acacia_audio_voice::voice::preset::EffectDefinition::BuiltIn(
                            acacia_audio_effects::effects::AudioEffectConfig::ConvolutionReverb { ir, .. },
                        ) => Some($reference(ir)),
                        _ => None,
                    })
                    .filter($keep_ir),
            )
    }};
}

/// An authored event. Scripts load it as an asset and play it; its content is
/// made in the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioEvent {
    pub(crate) definition: Arc<AudioEventDefinition>,
}

impl From<AudioEventDefinition> for AudioEvent {
    fn from(definition: AudioEventDefinition) -> Self {
        Self {
            definition: Arc::new(definition),
        }
    }
}

impl Resource for AudioEvent {}

impl Asset for AudioEvent {
    const TYPE_NAME: &'static str = "acacia.audio.audioevent";
}

impl AudioEventDefinition {
    /// Decode the binary value form and validate it.
    pub fn from_value(value: Value) -> Result<Self, AudioError> {
        let definition: Self =
            acacia_binary::from_value(value).map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
        definition.validate()?;
        Ok(definition)
    }
    fn validate_parameters(&self) -> Result<(), AudioError> {
        for (index, parameter) in self.parameters.iter().enumerate() {
            nested_field(&format!("parameters[{index}]"), parameter.validate())?;
            if self.parameters[..index]
                .iter()
                .any(|earlier| earlier.name == parameter.name)
            {
                return Err(AudioError::InvalidEvent(format!(
                    "parameters[{index}].name: duplicate parameter '{}'",
                    parameter.name
                )));
            }
        }
        Ok(())
    }

    /// Every curve must drive a parameter the event defines or a built-in.
    /// An event parameter may shadow a built-in name.
    fn validate_automation(&self) -> Result<(), AudioError> {
        for (index, automation) in self.automation.iter().enumerate() {
            if automation.target == acacia_audio_mixer::event::automation::AutomationTarget::Transposition
                && !self.instrument.has_audio()
            {
                return Err(AudioError::InvalidEvent(format!(
                    "automation[{index}].target: this instrument has no audio to transpose"
                )));
            }
            let name = automation.parameter.as_str();
            let defined = self.parameters.iter().find(|parameter| parameter.name == name);
            if defined.is_none() && BuiltinParameter::from_name(name).is_err() {
                let builtins: Vec<&str> = BuiltinParameter::ALL.into_iter().map(BuiltinParameter::name).collect();
                return Err(AudioError::InvalidEvent(format!(
                    "automation[{index}].parameter: unknown parameter '{name}'; it is neither \
                     defined by the event nor one of the built-ins {builtins:?}"
                )));
            }
            nested_field(
                &format!("automation[{index}].target"),
                automation
                    .target
                    .validate(&self.instrument, &self.bus, automation.points()),
            )?;
        }
        Ok(())
    }
}

impl AssetReferences for AudioEventDefinition {
    fn asset_references(&self) -> impl Iterator<Item = &str> {
        walk_asset_references!(self, iter, event, references, String::as_str, |_| true)
    }

    /// Asset references used by importers, including per-voice impulse responses.
    /// An unset impulse response has nothing to rewrite, so it is left out.
    fn asset_references_mut(&mut self) -> Vec<&mut String> {
        walk_asset_references!(
            self,
            iter_mut,
            event_mut,
            references_mut,
            std::convert::identity,
            |ir: &&mut String| !ir.is_empty(),
            mut
        )
        .collect()
    }
}

impl Validate for AudioEventDefinition {
    fn validate(&self) -> Result<(), AudioError> {
        nested_field(
            "time_stretch",
            super::time_stretch::validate(&self.instrument, self.time_stretch),
        )?;
        if self.concurrency.len() > 8 {
            return Err(AudioError::InvalidEvent(
                "concurrency: an event can join at most eight concurrency groups".into(),
            ));
        }
        for (index, name) in self.concurrency.iter().enumerate() {
            acacia_audio_mixer::event::concurrency::validate_name(name).map_err(|error| match error {
                AudioError::InvalidParameter { reason, .. } => {
                    AudioError::InvalidEvent(format!("concurrency[{index}]: {reason}"))
                }
                other => other,
            })?;
            if self.concurrency[..index].contains(name) {
                return Err(AudioError::InvalidEvent(format!(
                    "concurrency[{index}]: duplicate concurrency group"
                )));
            }
        }
        if self.name.is_empty() {
            return Err(AudioError::InvalidEvent("name: must not be empty".to_string()));
        }
        if self.bus.is_empty() {
            return Err(AudioError::InvalidEvent("bus: must not be empty".to_string()));
        }
        if self.max_instances == 0 {
            return Err(AudioError::InvalidEvent(
                "max_instances: must be at least 1".to_string(),
            ));
        }
        nested_field("fade_in", self.fade_in.validate())?;
        nested_field("fade_out", self.fade_out.validate())?;
        nested_field("instrument", self.instrument.validate())?;
        if !self.instrument.owns_voices()
            && (!self.effects.is_empty()
                || !self.sends.is_empty()
                || !self.modulators.is_empty()
                || self.timeline != Timeline::default())
        {
            return Err(AudioError::InvalidEvent(
                "instrument: nested, snapshot and command instruments cannot hold voice presets \
                 or timeline markers/regions"
                    .into(),
            ));
        }
        self.validate_parameters()?;
        nested_field(
            "instrument",
            self.instrument.validate_parameter_references(&self.parameters),
        )?;
        self.validate_automation()?;
        if self.modulators.len() > acacia_audio_voice::voice::modulation::MAX_MODULATORS {
            return Err(AudioError::InvalidEvent(
                "modulators: at most eight slots are supported".into(),
            ));
        }
        for (index, modulator) in self.modulators.iter().enumerate() {
            nested_field(&format!("modulators[{index}]"), modulator.validate())?;
            if let acacia_audio_voice::voice::modulation::AudioModulationTarget::EffectParameter {
                slot, parameter, ..
            } = modulator.target()
                && parameter.kind() == acacia_audio_effects::effects::AudioEffectKind::Custom
                && self
                    .effects
                    .get(slot)
                    .is_none_or(|effect| effect.effect.kind() != acacia_audio_effects::effects::AudioEffectKind::Custom)
            {
                return Err(AudioError::InvalidEvent(format!(
                    "modulators[{index}]: custom modulation requires a registered effect in its target slot"
                )));
            }
        }
        self.initial_sends()?;
        if self.effects.len() > acacia_audio_effects::MAX_EFFECTS {
            return Err(AudioError::InvalidEvent(
                "effects: at most eight slots are supported".into(),
            ));
        }
        for (index, effect) in self.effects.iter().enumerate() {
            nested_field(&format!("effects[{index}]"), effect.validate())?;
        }
        nested_field("timeline", self.timeline.validate())?;
        // An entry of a continuous sequence plays once, and its length places the next.
        if self.instrument.is_continuous_sequence() && self.timeline.loop_region.is_some() {
            return Err(AudioError::InvalidEvent(
                "timeline.loop_region: a continuous sequence plays each entry once, and its \
                 length places the next, so it cannot have a loop region. Remove the region or \
                 use step mode"
                    .into(),
            ));
        }
        self.timeline.validate_transitions(self)
    }
}

/// Wrap serde's own error so an unknown `type` tag names the field.
fn deserialize_instrument<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Instrument, D::Error> {
    Instrument::deserialize(deserializer).map_err(|error| {
        let error = error.to_string();
        let field = if error.contains("variant") || error.contains("`type`") {
            "instrument.type"
        } else {
            "instrument"
        };
        D::Error::custom(format!("{field}: {error}"))
    })
}

pub struct AudioEventLoader;

impl AssetLoader for AudioEventLoader {
    type Asset = AudioEvent;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<AudioEvent, AssetError> {
        let value = binary_value::decode(bytes).map_err(acacia_loader::engine::asset_error_from_binary)?;
        AudioEventDefinition::from_value(value)
            .map(AudioEvent::from)
            .map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/event/mod.rs"]
pub(crate) mod tests;

pub trait AudioEventInternal: Sized {
    fn initial_sends(
        &self,
    ) -> Result<
        [Option<acacia_audio_voice::voice::routing::VoiceSend>; acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
        AudioError,
    >;
}

impl AudioEventInternal for AudioEventDefinition {
    fn initial_sends(
        &self,
    ) -> Result<
        [Option<acacia_audio_voice::voice::routing::VoiceSend>; acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
        AudioError,
    > {
        use acacia_audio_voice::voice::routing::{MAX_VOICE_SENDS, update_send};
        if self.sends.len() > MAX_VOICE_SENDS {
            return Err(AudioError::InvalidEvent(
                "sends: at most eight routes are supported".into(),
            ));
        }
        let mut sends = [None; MAX_VOICE_SENDS];
        for (index, send) in self.sends.iter().enumerate() {
            nested_field(&format!("sends[{index}]"), update_send(&mut sends, *send))?;
        }
        Ok(sends)
    }
}
