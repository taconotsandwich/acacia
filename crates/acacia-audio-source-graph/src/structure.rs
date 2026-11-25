use super::GraphLayout;
use super::GraphNodePin;
use super::GraphSignal;
use super::definition::{SourceGraphDefinition, SourceGraphNodeKind};
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::GraphError;
use acacia_audio_core::GraphErrorInternal;

impl<H: ControlHost> SourceGraphDefinition<H> {
    /// Check serializable structure without requiring runtime processors to be
    /// installed in an importer. Registered parameter schemas are checked by
    /// `validate` and `prepare` before any graph can execute.
    pub fn validate_structure(&self) -> Result<(), GraphError> {
        self.structure_layout().map(|_| ())
    }

    pub fn audio_output_channels(&self) -> Result<u16, GraphError> {
        let layout = self.structure_layout()?;
        match layout
            .outputs
            .iter()
            .find(|pin| pin.name == "audio")
            .map(|pin| pin.signal)
        {
            Some(GraphSignal::Audio { channels }) => Ok(channels),
            _ => Err(GraphError::new(None, Some("audio"), "missing audio output")),
        }
    }

    test_access! {

        pub(crate) fn structure_layout(&self) -> Result<GraphLayout, GraphError> {
            self.validate_layout(|node| {
                let SourceGraphNodeKind::Effect { effect, .. } = &node.kind else {
                    return Ok(node.kind.input_pins_with(&[]));
                };
                if let acacia_audio_voice::voice::preset::EffectDefinition::BuiltIn(config) = &effect.effect {
                    return Ok(node.kind.input_pins_with(config.kind().params()));
                }
                let mut pins = node.kind.input_pins_with(&[]);
                for edge in self
                    .connections
                    .iter()
                    .filter(|edge| edge.to.node == node.id)
                {
                    if edge.to.pin == "audio" || pins.iter().any(|pin| pin.name == edge.to.pin) {
                        continue;
                    }
                    let index = edge
                        .to
                        .pin
                        .strip_prefix("param_")
                        .and_then(|value| value.parse::<usize>().ok())
                        .filter(|index| *index < acacia_audio_effects::dsp::MAX_DSP_PARAMETERS);
                    if index.is_none_or(|index| edge.to.pin != format!("param_{index}")) {
                        return Err(GraphError::new(
                            Some(node.id),
                            Some(&edge.to.pin),
                            "unknown input pin",
                        ));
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
                        .ok_or_else(|| {
                            GraphError::new(
                                Some(edge.from.node),
                                Some(&edge.from.pin),
                                "unknown output pin",
                            )
                        })?;
                    if !matches!(
                        signal,
                        GraphSignal::Float | GraphSignal::Integer | GraphSignal::Boolean
                    ) {
                        return Err(GraphError::new(
                            Some(node.id),
                            Some(&edge.to.pin),
                            "effect parameters require scalar value pins",
                        ));
                    }
                    // This temporary layout checks topology only. It is never
                    // exposed as a resolved schema or used to prepare processors.
                    pins.push(GraphNodePin {
                        name: edge.to.pin.clone(),
                        signal,
                        required: false,
                    });
                }
                Ok(pins)
            })
        }
    }
}
