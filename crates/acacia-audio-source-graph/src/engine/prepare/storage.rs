use crate::definition::AudioSourceGraphDefinition as ControlDefinition;
use crate::definition::SourceGraphNodeKind;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_voice::voice::preset::EffectDefinitionInternal;

use acacia_audio_core::memory::AudioMemoryInternal;
use std::collections::BTreeSet;

use super::{PreparedNode, Program, Sample};
use crate::{
    AudioGraphInterfacePin, AudioGraphNodeLayout, AudioGraphNodePin, GraphConnection, GraphOutput, SourceGraphNode,
};
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioMemoryCategory};

// Rust's B-tree has eleven entries and twelve edges per internal node. Except
// for the root, completed insertion trees contain at least five entries per
// node. Charge every node as internal, including alignment between fields.
// Preparation also admits a spare path for bulk construction and splitting.
fn tree_node_bytes<K, V>() -> u64 {
    let layout = std::alloc::Layout::new::<[usize; 13]>()
        .extend(std::alloc::Layout::new::<[u16; 2]>())
        .unwrap()
        .0
        .extend(std::alloc::Layout::new::<[K; 11]>())
        .unwrap()
        .0
        .extend(std::alloc::Layout::new::<[V; 11]>())
        .unwrap()
        .0;
    layout.pad_to_align().size() as u64
}

fn tree_bytes<K, V>(entries: u64) -> u64 {
    if entries == 0 {
        0
    } else {
        (1 + entries / 5).saturating_mul(tree_node_bytes::<K, V>())
    }
}

fn array<T>(count: u64) -> u64 {
    count.saturating_mul(size_of::<T>() as u64)
}

fn growing_array<T>(count: u64) -> u64 {
    array::<T>(if count == 0 { 0 } else { count.saturating_mul(2).max(4) })
}

fn kind_bytes<H: ControlHost>(kind: &SourceGraphNodeKind<H>) -> u64 {
    match kind {
        SourceGraphNodeKind::Input { name, .. } => name.len() as u64,
        SourceGraphNodeKind::Clip { clip, .. } | SourceGraphNodeKind::Granular { clip, .. } => clip.len() as u64,
        SourceGraphNodeKind::Effect { effect, .. } => {
            array::<(usize, acacia_audio_effects::AudioEffectParameterValue<'static>)>(effect.parameters.len() as u64)
                .saturating_add(effect.effect.owned_bytes() as u64)
                .saturating_add(
                    effect
                        .parameters
                        .iter()
                        .map(|(_, value)| match value {
                            acacia_audio_effects::AudioEffectParameterValue::Data(data) => data.len() as u64,
                            _ => 0,
                        })
                        .fold(0u64, u64::saturating_add),
                )
        }
        SourceGraphNodeKind::Modal { options } => array::<crate::ModalMode>(options.modes.len() as u64),
        _ => 0,
    }
}

fn pin_counts<H: ControlHost>(kind: &SourceGraphNodeKind<H>) -> (u64, u64) {
    use SourceGraphNodeKind as K;
    let inputs = match kind {
        K::Input { .. } | K::Constant { .. } | K::OnStart => 0,
        K::Oscillator { .. }
        | K::Gain { .. }
        | K::Math { .. }
        | K::Greater
        | K::Interval { .. }
        | K::TriggerGate
        | K::SampleHold { .. }
        | K::Wind { .. }
        | K::Modal { .. } => 2,
        K::Clip { .. } | K::Select { .. } => 3,
        K::Granular { .. } => 5,
        K::Effect { effect, .. } => {
            1 + match &effect.effect {
                acacia_audio_voice::voice::preset::EffectDefinition::BuiltIn(config) => {
                    acacia_audio_effects::engine::effect_params(config.kind()).len() as u64
                }
                acacia_audio_voice::voice::preset::EffectDefinition::Registered { .. } => {
                    acacia_audio_effects::effects::MAX_AUDIO_EFFECT_PARAMETERS as u64
                }
            }
        }
        K::Mix { inputs, .. } | K::TriggerMerge { inputs } => u64::from(*inputs),
        K::Delay { .. } => 1,
    };
    let outputs = if matches!(
        kind,
        K::Oscillator { .. } | K::Clip { .. } | K::Granular { .. } | K::Modal { .. }
    ) {
        2
    } else {
        1
    };
    (inputs, outputs)
}
/// The memory a prepared graph holds until it is dropped.
pub struct Storage {
    pub(crate) retained: MemoryReservation,
    _preparation: MemoryReservation,
}

impl Storage {
    pub fn admit<H: ControlHost>(definition: &ControlDefinition<H>, memory: &AudioMemory) -> Result<Self, AudioError> {
        let n = definition.nodes.len() as u64;
        let e = definition.connections.len() as u64;
        let o = definition.outputs.len() as u64;
        let (mut inputs, mut pin_inputs, mut pin_outputs, mut clips) = (0u64, 0u64, 0u64, 0u64);
        let mut retained = arc_storage_bytes::<Program>() as u64;
        let mut add = |bytes: u64| retained = retained.saturating_add(bytes);
        add(array::<SourceGraphNode>(n));
        add(array::<GraphConnection>(e));
        add(array::<GraphOutput>(o));
        for node in &definition.nodes {
            // Both the authored recipe and the executable node retain a copy.
            add(kind_bytes(&node.kind).saturating_mul(2));
            let (i, o) = pin_counts(&node.kind);
            pin_inputs = pin_inputs.saturating_add(i);
            pin_outputs = pin_outputs.saturating_add(o);
            match &node.kind {
                SourceGraphNodeKind::Input { name, .. } => {
                    inputs += 1;
                    // Layout name and source pin, plus the input-name lookup.
                    add((name.len() as u64).saturating_mul(2).saturating_add(3));
                }
                SourceGraphNodeKind::Clip { clip, .. } | SourceGraphNodeKind::Granular { clip, .. } => {
                    clips += 1;
                    add(clip.len() as u64);
                }
                #[cfg(feature = "convolution")]
                SourceGraphNodeKind::Effect { effect, .. } => {
                    if let acacia_audio_voice::voice::preset::EffectDefinition::BuiltIn(
                        acacia_audio_effects::AudioEffectConfig::ConvolutionReverb { ir, .. },
                    ) = &effect.effect
                    {
                        clips += 1;
                        add(ir.len() as u64);
                    }
                }
                _ => {}
            }
        }
        for edge in &definition.connections {
            add(edge.from.pin.len() as u64);
            add(edge.to.pin.len() as u64);
        }
        for output in &definition.outputs {
            // Authored output and the resolved layout both own these strings.
            add((output.name.len() as u64).saturating_mul(2));
            add((output.source.pin.len() as u64).saturating_mul(2));
        }
        add(array::<AudioGraphNodeLayout>(n));
        add(array::<u32>(n));
        add(growing_array::<AudioGraphInterfacePin>(inputs));
        add(growing_array::<AudioGraphInterfacePin>(o));
        // Pin vectors in the retained layout are exact clones. Names are static
        // or formatted in_{u16}/param_{index}; sixteen bytes covers their capacity.
        let pins = pin_inputs.saturating_add(pin_outputs);
        add(array::<AudioGraphNodePin>(pins));
        add(pins.saturating_mul(16));
        add(array::<PreparedNode>(n));
        add(array::<Option<usize>>(pin_inputs));
        add(array::<usize>(pin_outputs));
        add(array::<usize>(n.saturating_mul(2))); // execution order and delays
        add(array::<Sample>(pin_outputs.saturating_add(inputs)));
        add(tree_bytes::<String, std::sync::Arc<AudioClip>>(clips));
        add(tree_bytes::<String, usize>(inputs));

        // The retained allowance also bounds simultaneous vector growth/boxing,
        // the first pin tables (cloned into GraphLayout), and compilation tables.
        let mut temporary = retained;
        let mut add = |bytes: u64| temporary = temporary.saturating_add(bytes);
        add(tree_bytes::<u32, usize>(n).saturating_mul(2));
        add(tree_bytes::<&str, ()>(inputs.saturating_add(o)));
        add(tree_bytes::<(usize, &str), ()>(e));
        add(tree_bytes::<(u32, &str), usize>(pin_outputs));
        add(array::<Vec<AudioGraphNodePin>>(n.saturating_mul(2)));
        add(growing_array::<(usize, usize)>(e));
        // DependencyGraph temporarily owns both adjacency sets and vectors.
        let forest_nodes = n.saturating_add(e / 5).saturating_mul(2);
        add(forest_nodes.saturating_mul(tree_node_bytes::<usize, ()>()));
        add(array::<BTreeSet<usize>>(n.saturating_mul(2)));
        add(array::<Vec<usize>>(n.saturating_mul(2)));
        add(array::<usize>(e.saturating_mul(2).saturating_add(n.saturating_mul(6))));
        // Ready-set bulk construction, sorting and temporary split paths. One
        // full node per graph node also covers all possible tree heights.
        add(n.saturating_mul(tree_node_bytes::<usize, ()>()));
        // Effect validation's parameter vector is shorter than its pin table.
        add(growing_array::<f32>(pin_inputs));
        let mut storage = memory.reserve(AudioMemoryCategory::Dsp, retained.saturating_add(temporary))?;
        Ok(Self {
            retained: storage.split(retained),
            _preparation: storage,
        })
    }
}
