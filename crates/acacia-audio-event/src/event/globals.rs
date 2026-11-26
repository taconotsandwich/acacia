use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{
    MemoryReservation, buffer::DspBuffer, table::Table, vector::Growth,
};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::parameter_value::{ParameterValue, invalid};
use acacia_audio_mixer::{
    event::parameter::ParameterDefinition, event::parameter::ParameterFlags,
    event::parameter::ParameterKind,
};

pub(super) struct GlobalParameter {
    pub definition: ParameterDefinition,
    pub value: ParameterValue,
    _storage: MemoryReservation,
}

pub(super) type GlobalTable = Table<String, GlobalParameter>;

pub(super) struct PreparedGlobals {
    growth: Growth<(String, GlobalParameter)>,
    entries: DspBuffer<Option<(String, GlobalParameter)>>,
}

impl PreparedGlobals {
    pub fn new(
        globals: &GlobalTable,
        definition: &AudioEventDefinition,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        Self::from_parameters(globals, &definition.parameters, memory)
    }

    /// Rows for the global and owner parameters of `parameters` that `globals`
    /// does not hold yet.
    pub fn from_parameters(
        globals: &GlobalTable,
        parameters: &[ParameterDefinition],
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let mut missing = parameters.iter().filter(|parameter| {
            parameter
                .flags
                .intersects(ParameterFlags::GLOBAL | ParameterFlags::OWNER)
                && !globals.contains_key(&parameter.name)
        });
        let count = missing.clone().count();
        let growth = globals.prepare_growth(count, memory)?;
        let entries = DspBuffer::try_from_fn(count, memory, |_| {
            let parameter = missing.next().expect("counted global parameter");
            let storage = memory.reserve(AudioMemoryCategory::Dsp, payload_bytes(parameter)?)?;
            Ok(Some((
                parameter.name.clone(),
                GlobalParameter {
                    definition: parameter.clone(),
                    value: ParameterValue::new(parameter),
                    _storage: storage,
                },
            )))
        })?;
        Ok(Self { growth, entries })
    }

    pub fn install(self, globals: &mut GlobalTable) {
        let Self {
            growth,
            mut entries,
        } = self;
        globals.commit_growth(growth);
        for entry in &mut entries {
            let (name, parameter) = entry.take().expect("prepared global parameter");
            globals.insert_reserved(name, parameter);
        }
    }
}

fn payload_bytes(parameter: &ParameterDefinition) -> Result<u64, AudioError> {
    let mut bytes = parameter.name.len().checked_mul(2);
    if let ParameterKind::Labeled { labels, .. } = &parameter.kind {
        bytes = bytes.and_then(|bytes| {
            labels
                .len()
                .checked_mul(size_of::<String>())?
                .checked_add(bytes)
        });
        for label in labels {
            bytes = bytes.and_then(|bytes| bytes.checked_add(label.len()));
        }
    }
    bytes
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .map(|bytes| bytes as u64)
        .ok_or_else(|| invalid("global parameter storage exceeds the addressable range"))
}
