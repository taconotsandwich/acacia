use super::AudioGraphLayout;
use super::AudioGraphNodePin;
use super::AudioGraphSignal;
use super::definition::{AudioSourceGraphDefinition, SourceGraphNodeKind};
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::GraphError;
use acacia_audio_core::GraphErrorInternal;

impl<H: ControlHost> AudioSourceGraphDefinition<H> {
    /// Check serializable structure without requiring runtime processors to be
    /// installed in an importer. Registered parameter schemas are checked by
    /// `validate` and `prepare` before any graph can execute.
    pub fn validate_structure(&self) -> Result<(), GraphError> {
        self.structure_layout().map(|_| ())
    }

    pub(crate) fn audio_output_channels(&self) -> Result<u16, GraphError> {
        let layout = self.structure_layout()?;
        match layout
            .outputs
            .iter()
            .find(|pin| pin.name == "audio")
            .map(|pin| pin.signal)
        {
            Some(AudioGraphSignal::Audio { channels }) => Ok(channels),
            _ => Err(GraphError::new(None, Some("audio"), "missing audio output")),
        }
    }

    pub(crate) fn structure_layout(&self) -> Result<AudioGraphLayout, GraphError> {
        self.validate_layout(|node| {
            let SourceGraphNodeKind::Effect { effect, .. } = &node.kind else {
                return Ok(node.kind.input_pins_with(&[]));
            };
            if let acacia_audio_voice::voice::preset::EffectDefinition::BuiltIn(config) = &effect.effect {
                return Ok(node
                    .kind
                    .input_pins_with(acacia_audio_effects::engine::effect_params(config.kind())));
            }
            let mut pins = node.kind.input_pins_with(&[]);
            for edge in self.connections.iter().filter(|edge| edge.to.node == node.id) {
                if edge.to.pin == "audio" || pins.iter().any(|pin| pin.name == edge.to.pin) {
                    continue;
                }
                let index = edge
                    .to
                    .pin
                    .strip_prefix("param_")
                    .and_then(|value| value.parse::<usize>().ok())
                    .filter(|index| *index < acacia_audio_effects::effects::MAX_AUDIO_EFFECT_PARAMETERS);
                if index.is_none_or(|index| edge.to.pin != format!("param_{index}")) {
                    return Err(GraphError::new(Some(node.id), Some(&edge.to.pin), "unknown input pin"));
                }
                let signal = self
                    .nodes
                    .iter()
                    .find(|source| source.id == edge.from.node)
                    .and_then(|source| {
                        source
                            .kind
                            .output_pins()
                            .into_iter()
                            .find(|pin| pin.name == edge.from.pin)
                    })
                    .map(|pin| pin.signal)
                    .ok_or_else(|| GraphError::new(Some(edge.from.node), Some(&edge.from.pin), "unknown output pin"))?;
                if !matches!(
                    signal,
                    AudioGraphSignal::Float | AudioGraphSignal::Integer | AudioGraphSignal::Boolean
                ) {
                    return Err(GraphError::new(
                        Some(node.id),
                        Some(&edge.to.pin),
                        "effect parameters require scalar value pins",
                    ));
                }
                // This temporary layout checks topology only. It is never
                // exposed as a resolved schema or used to prepare processors.
                pins.push(AudioGraphNodePin {
                    name: edge.to.pin.clone(),
                    signal,
                    required: false,
                });
            }
            Ok(pins)
        })
    }
}
