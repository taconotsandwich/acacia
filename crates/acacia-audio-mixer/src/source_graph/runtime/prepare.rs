use crate::ports::ControlHost;
use crate::preset::effect::EffectPresetInternal;
use crate::source_graph::definition::SourceGraphDefinition as ControlDefinition;

use super::super::{GraphLayout, SourceGraphOptions};
use super::*;
use crate::voice::granular::engine::GranulatorInternal;
use acacia_audio_core::GraphErrorInternal;
use acacia_audio_core::memory::AudioMemoryInternal;

#[cfg(feature = "test-support")]
pub mod storage;
#[cfg(not(feature = "test-support"))]
pub(crate) mod storage;

type ClipFactory<'a> = dyn FnMut(
        u32,
        &AudioClip,
        bool,
        bool,
    ) -> Result<Box<crate::mixer::state::GraphClip>, acacia_audio_core::AudioError>
    + 'a;
test_access! {

#[derive(Debug)]
struct PreparedNode {
    id: u32,
    kind: SourceGraphNodeKind,
    inputs: Box<[Option<usize>]>,
    outputs: Box<[usize]>,
}
}

test_access! {

#[derive(Debug)]
pub(crate) struct Program {
    pub(crate) definition: SourceGraphDefinition,
    pub(crate) layout: GraphLayout,
    pub(crate) rate: u32,
    pub(crate) options: SourceGraphOptions,
    pub(crate) clips: BTreeMap<String, Arc<AudioClip>>,
    nodes: Box<[PreparedNode]>,
    effects: DspBuffer<Option<crate::preset::effect::PresetParameters>>,
    order: Box<[usize]>,
    delays: Box<[usize]>,
    values: Box<[Sample]>,
    input_values: Box<[Sample]>,
    input_names: BTreeMap<String, usize>,
    output: usize,
    completion: Option<usize>,
    channels: usize,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl Program {
    pub(crate) fn new<H: ControlHost>(
        definition: &ControlDefinition<H>,
        layout: GraphLayout,
        rate: u32,
        options: SourceGraphOptions,
        clips: BTreeMap<String, Arc<AudioClip>>,
        effects: DspBuffer<Option<crate::preset::effect::PresetParameters>>,
        storage: acacia_audio_core::memory::MemoryReservation,
    ) -> Result<Self, GraphError> {
        let definition = definition.runtime_definition();
        if !options.tail_seconds.is_finite() || !(0.0..=600.0).contains(&options.tail_seconds) {
            return Err(GraphError::new(
                None,
                None,
                "tail duration must be finite and in 0..=600 seconds",
            ));
        }
        if !(1..=4096).contains(&options.control_capacity) {
            return Err(GraphError::new(
                None,
                None,
                "control capacity must be in 1..=4096",
            ));
        }
        let audio = layout
            .outputs
            .iter()
            .find(|pin| pin.name == "audio")
            .ok_or_else(|| {
                GraphError::new(
                    None,
                    Some("audio"),
                    "playback requires a named audio output",
                )
            })?;
        let GraphSignal::Audio { channels } = audio.signal else {
            return Err(GraphError::new(
                None,
                Some("audio"),
                "playback output must carry audio",
            ));
        };
        let completion = layout.outputs.iter().find(|pin| pin.name == "finished");
        if completion.is_some_and(|pin| pin.signal != GraphSignal::Trigger) {
            return Err(GraphError::new(
                None,
                Some("finished"),
                "completion output must carry triggers",
            ));
        }
        let mut indices = BTreeMap::new();
        for (index, node) in definition.nodes.iter().enumerate() {
            indices.insert(node.id, index);
        }
        let mut output_slots = BTreeMap::new();
        let mut values = Vec::new();
        for node in &layout.nodes {
            for pin in &node.outputs {
                output_slots.insert((node.id, pin.name.as_str()), values.len());
                values.push(Sample::zero(pin.signal));
            }
        }
        let mut input_names = BTreeMap::new();
        for (index, input) in layout.inputs.iter().enumerate() {
            input_names.insert(input.name.clone(), index);
        }
        let mut input_values: Vec<_> = layout
            .inputs
            .iter()
            .map(|input| Sample::zero(input.signal))
            .collect();
        let mut nodes = Vec::new();
        let mut delays = Vec::new();
        for (index, node) in definition.nodes.iter().enumerate() {
            if let SourceGraphNodeKind::Input {
                name,
                signal,
                default,
            } = &node.kind
            {
                if matches!(signal, GraphSignal::Audio { .. }) {
                    return Err(GraphError::new(
                        Some(node.id),
                        Some("out"),
                        "root audio inputs require a subgraph connection",
                    ));
                }
                if let Some(value) = default {
                    input_values[input_names[name]] = (*value).into();
                }
            }
            if let SourceGraphNodeKind::Clip { clip, .. } = &node.kind
                && let acacia_audio_core::AudioClipData::Streaming { codec, .. } = clips[clip].data
                && !acacia_audio_codec::stream::decoder::codec_enabled(codec)
            {
                return Err(GraphError::new(
                    Some(node.id),
                    Some("clip"),
                    "streaming codec is disabled",
                ));
            }
            let pins = &layout.nodes[index];
            let inputs = pins
                .inputs
                .iter()
                .map(|pin| {
                    definition
                        .connections
                        .iter()
                        .find(|edge| edge.to.node == node.id && edge.to.pin == pin.name)
                        .map(|edge| output_slots[&(edge.from.node, edge.from.pin.as_str())])
                })
                .collect();
            let outputs = pins
                .outputs
                .iter()
                .map(|pin| output_slots[&(node.id, pin.name.as_str())])
                .collect();
            if matches!(node.kind, SourceGraphNodeKind::Delay { .. }) {
                delays.push(index);
            }
            nodes.push(PreparedNode {
                id: node.id,
                kind: node.kind.clone(),
                inputs,
                outputs,
            });
        }
        let output = output_slots[&(audio.source.node, audio.source.pin.as_str())];
        let completion =
            completion.map(|pin| output_slots[&(pin.source.node, pin.source.pin.as_str())]);
        Ok(Self {
            definition,
            order: layout
                .execution_order
                .iter()
                .map(|id| indices[id])
                .collect(),
            layout,
            rate,
            options,
            clips,
            effects,
            nodes: nodes.into_boxed_slice(),
            delays: delays.into_boxed_slice(),
            values: values.into_boxed_slice(),
            input_values: input_values.into_boxed_slice(),
            input_names,
            output,
            completion,
            channels: usize::from(channels),
            _storage: storage,
        })
    }

    pub(crate) fn has_streams(&self) -> bool {
        self.clips.values().any(|clip| {
            matches!(
                clip.data,
                acacia_audio_core::AudioClipData::Streaming { .. }
            )
        })
    }
    test_access! {

        pub(crate) fn clips(&self) -> impl Iterator<Item = &AudioClip> {
            self.clips.values().map(AsRef::as_ref)
        }
    }

    test_access! {
        pub(crate) fn instantiate(
            self: &Arc<Self>,
            streams: Option<crate::stream::restart::GraphStreamContext<'_>>,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Box<GraphRenderer>, acacia_audio_core::AudioError> {
            self.instantiate_clips(memory, &mut |_, clip, looping, autoplay| {
                crate::mixer::state::GraphClip::new(clip, self.rate, looping, autoplay, streams, memory)
            })
        }
    }

    test_access! {

        pub(crate) fn instantiate_clips(
            self: &Arc<Self>,
            memory: &acacia_audio_core::AudioMemory,
            clips: &mut ClipFactory<'_>,
        ) -> Result<Box<GraphRenderer>, acacia_audio_core::AudioError> {
            let storage = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Dsp,
                size_of::<GraphRenderer>() as u64,
            )?;
            let nodes = DspBuffer::try_from_fn(self.nodes.len(), memory, |index| {
                let node = &self.nodes[index];
                Ok(Node {
                    inputs: DspBuffer::copy_from(&node.inputs, memory)?,
                    outputs: DspBuffer::copy_from(&node.outputs, memory)?,
                    state: node_state(
                        node,
                        self.effects[index].as_ref(),
                        self.rate,
                        &self.clips,
                        &self.input_names,
                        clips,
                        memory,
                    )?,
                })
            })?;
            let order = DspBuffer::copy_from(&self.order, memory)?;
            let delays = DspBuffer::copy_from(&self.delays, memory)?;
            let values = DspBuffer::copy_from(&self.values, memory)?;
            let input_values = DspBuffer::copy_from(&self.input_values, memory)?;
            let input_signals = DspBuffer::try_from_fn(self.layout.inputs.len(), memory, |index| {
                Ok(self.layout.inputs[index].signal)
            })?;
            let (pending, control) = controls::PendingControls::new(
                self.options.control_capacity as usize,
                &self.layout.inputs,
                memory,
            )?;
            Ok(Box::new(GraphRenderer {
                program: Arc::clone(self),
                recording_assets: super::GraphAssets::new(self, &nodes, memory)?,
                id: control.id,
                nodes,
                order,
                delays,
                values,
                input_values,
                input_signals,
                output: self.output,
                completion: self.completion,
                channels: self.channels,
                rate: self.rate,
                tail_limit: (f64::from(self.options.tail_seconds) * f64::from(self.rate)).round()
                    as u64,
                tail_remaining: None,
                pending,
                control: Some(control),
                _storage: storage,
            }))
        }
    }
}

fn node_state(
    node: &PreparedNode,
    parameters: Option<&crate::preset::effect::PresetParameters>,
    rate: u32,
    clips: &BTreeMap<String, Arc<AudioClip>>,
    inputs: &BTreeMap<String, usize>,
    prepare_clip: &mut ClipFactory<'_>,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<NodeState, acacia_audio_core::AudioError> {
    use SourceGraphNodeKind as Kind;
    let id = node.id;
    let kind = &node.kind;
    let fail = |message: String| {
        acacia_audio_core::AudioError::InvalidGraph(GraphError::new(Some(id), None, message))
    };
    Ok(match kind {
        Kind::Input { name, .. } => NodeState::Input(inputs[name]),
        Kind::Constant { value } => NodeState::Constant(*value),
        Kind::Oscillator { options } => NodeState::Oscillator {
            source: crate::voice::oscillator::Oscillator::new(*options),
            options: *options,
        },
        Kind::Clip {
            clip,
            looping,
            autoplay,
            ..
        } => NodeState::Clip(prepare_clip(id, &clips[clip], *looping, *autoplay).map_err(
            |error| match error {
                acacia_audio_core::AudioError::NoVoiceSlot
                | acacia_audio_core::AudioError::CommandQueueFull
                | acacia_audio_core::AudioError::MemoryBudget { .. } => error,
                _ => fail(error.to_string()),
            },
        )?),
        Kind::Granular {
            clip,
            options,
            autoplay,
        } => NodeState::Granular {
            source: crate::voice::granular::Granulator::new(&clips[clip], *options, memory)
                .map_err(|error| match error {
                    acacia_audio_core::AudioError::MemoryBudget { .. } => error,
                    _ => fail(error.to_string()),
                })?,
            playing: *autoplay,
        },
        Kind::Effect { effect, channels } => {
            let channels = usize::from(*channels);
            let parameters = parameters.expect("prepared effect schema");
            #[allow(unused_mut)]
            let mut processor = effect
                .prepare_resolved(
                    parameters,
                    crate::RenderLimits::new(1, channels),
                    rate,
                    memory,
                )?
                .into_effect();
            if processor.sidechain().is_some() {
                return Err(fail(
                    "bus detector input requires a voice or bus effect chain".into(),
                ));
            }
            #[cfg(feature = "convolution")]
            if let crate::EffectDefinition::BuiltIn(
                config @ acacia_audio_effects::DspEffectConfig::ConvolutionReverb { ir, .. },
            ) = &effect.effect
            {
                processor = crate::dsp::chain::impulse_response::prepare_impulse_clip(
                    config,
                    &clips[ir],
                    crate::RenderLimits::new(1, channels),
                    rate,
                    &acacia_audio_core::SpeakerLayout::for_channels(channels as u16)?,
                    memory,
                )
                .map_err(|error| match error {
                    acacia_audio_core::AudioError::MemoryBudget { .. } => error,
                    _ => fail(error.to_string()),
                })?
                .into_effect();
                for (index, value) in &effect.parameters {
                    if !processor.set_param(*index, value.borrowed()) {
                        return Err(fail("effect rejected a preset parameter".into()));
                    }
                }
            }
            NodeState::Effect {
                effect: processor,
                channels,
                bypass: effect.bypass,
            }
        }
        Kind::Gain { gain, channels } => NodeState::Gain {
            gain: *gain,
            channels: usize::from(*channels),
        },
        Kind::Mix { channels, .. } => NodeState::Mix {
            channels: usize::from(*channels),
        },
        Kind::Math { operation } => NodeState::Math(*operation),
        Kind::Greater => NodeState::Greater,
        Kind::Select { .. } => NodeState::Select,
        Kind::Delay { signal, frames } => {
            NodeState::Delay(delay::History::new(*signal, *frames, memory)?)
        }
        Kind::OnStart => NodeState::OnStart(false),
        Kind::Interval { seconds } => NodeState::Interval {
            period: (f64::from(*seconds) * f64::from(rate)).round().max(1.0),
            phase: 0.0,
        },
        Kind::TriggerMerge { .. } => NodeState::TriggerMerge,
        Kind::TriggerGate => NodeState::TriggerGate,
        Kind::SampleHold { initial } => {
            let storage = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Dsp,
                size_of::<Sample>() as u64,
            )?;
            NodeState::SampleHold {
                value: Box::new((*initial).into()),
                _storage: storage,
            }
        }
        Kind::Wind { options } => NodeState::Wind(super::super::wind::Wind::new(*options, rate)),
        Kind::Modal { options } => {
            NodeState::Modal(super::super::modal::Modal::new(options, rate, memory)?)
        }
    })
}
