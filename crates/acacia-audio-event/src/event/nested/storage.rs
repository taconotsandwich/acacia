use super::{AudioEventDefinition, EventInstance, Instrument, NestedState};
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;

/// The bus and parameter inheritance an instrument authors for its children.
pub(in crate::event) fn child_inheritance(instrument: &Instrument) -> (bool, bool) {
    match instrument {
        Instrument::Nested {
            inherit_bus,
            inherit_parameters,
            ..
        } => (*inherit_bus, *inherit_parameters),
        Instrument::Switch(switch) => (switch.child.inherit_bus, switch.child.inherit_parameters),
        Instrument::Playlist(playlist) => (
            playlist.child.inherit_bus,
            playlist.child.inherit_parameters,
        ),
        Instrument::Dialogue(dialogue) => (
            dialogue.child.inherit_bus,
            dialogue.child.inherit_parameters,
        ),
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Layered { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Programmer { .. } => (false, false),
        Instrument::MusicSwitch(music_switch) => (
            music_switch.child.inherit_bus,
            music_switch.child.inherit_parameters,
        ),
    }
}

pub(in crate::event) struct PreparedReference {
    reference: String,
    inherited_bus: Option<String>,
    ancestors: DspBuffer<Arc<AudioEventDefinition>>,
    inherited_parameters: DspBuffer<Option<f32>>,
    storage: MemoryReservation,
}

impl PreparedReference {
    pub fn new(
        source: &EventInstance,
        definition: &AudioEventDefinition,
        reference: &str,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let bus = source.nested.inherit_bus.then(|| source.bus());
        let bytes = reference
            .len()
            .checked_add(bus.map_or(0, str::len))
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or_else(|| {
                super::invalid("event reference storage exceeds the addressable range")
            })?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        let ancestors =
            DspBuffer::try_from_fn(source.nested.ancestors.len() + 1, memory, |index| {
                Ok(Arc::clone(
                    source
                        .nested
                        .ancestors
                        .get(index)
                        .unwrap_or(&source.definition),
                ))
            })?;
        let inherited_parameters = DspBuffer::filled(
            if matches!(
                source.definition.instrument,
                Instrument::Nested { .. }
                    | Instrument::Switch(_)
                    | Instrument::Playlist(_)
                    | Instrument::MusicSwitch(_)
                    | Instrument::Dialogue(_)
            ) {
                definition.parameters.len()
            } else {
                0
            },
            None,
            memory,
        )?;
        Ok(Self {
            reference: reference.to_owned(),
            inherited_bus: bus.map(str::to_owned),
            ancestors,
            inherited_parameters,
            storage,
        })
    }

    pub fn install(self, nested: &mut NestedState) {
        nested.reference = self.reference;
        nested.inherited_bus = self.inherited_bus;
        nested.ancestors = self.ancestors;
        nested.inherited_parameters = self.inherited_parameters;
        nested._reference_storage = Some(self.storage);
    }
}
