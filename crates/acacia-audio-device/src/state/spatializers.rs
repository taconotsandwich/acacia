use super::AudioState;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{
    AudioError,
    memory::{
        AudioMemoryCategory, MemoryReservation,
        vector::{DspVec, Insertion},
    },
};
use acacia_audio_dsp::processor::NativeSpatializerFactory;
use acacia_audio_mixer::{
    processor::registry::AudioProcessor, processor::registry::AudioProcessorId,
};
use acacia_audio_spatial::spatial::hrtf::{self, HrtfSpatializer, Spatializer};
use acacia_audio_spatial::spatial::renderers::PreparedSpatializersInternal;

type RustFactory = Box<dyn Fn(u32) -> Result<Box<dyn HrtfSpatializer>, AudioError> + Send + Sync>;

enum Factory {
    Rust {
        name: String,
        create: RustFactory,
        _storage: MemoryReservation,
    },
    Native(AudioProcessorId, NativeSpatializerFactory),
}

impl Factory {
    fn name(&self) -> &str {
        match self {
            Self::Rust { name, .. } => name,
            Self::Native(_, factory) => factory.name(),
        }
    }
}

struct DefaultName {
    name: String,
    _storage: MemoryReservation,
}

#[derive(Default)]
pub(super) struct Spatializers {
    factories: DspVec<Factory>,
    default: Option<DefaultName>,
}

pub struct PreparedNativeSpatializers<'a> {
    insertion: Insertion<'a, Factory>,
    count: usize,
}

impl PreparedNativeSpatializers<'_> {
    pub(crate) fn commit(self, processors: &[(AudioProcessorId, AudioProcessor)]) {
        let mut native = processors.iter().filter_map(|(id, processor)| {
            if let AudioProcessor::Spatializer(factory) = processor {
                Some(Factory::Native(*id, factory.clone()))
            } else {
                None
            }
        });
        self.insertion
            .commit((0..self.count).map(|_| native.next().expect("prepared native count")));
        assert!(
            native.next().is_none(),
            "all native registrations were prepared"
        );
    }
}

impl Spatializers {
    fn contains(&self, name: &str) -> bool {
        name == "panning"
            || (cfg!(feature = "hrtf") && name == "hrtf")
            || self.factories.iter().any(|entry| entry.name() == name)
    }

    fn default_name(&self) -> Option<&str> {
        self.default.as_ref().map(|value| value.name.as_str())
    }
    test_access! {

        pub(super) fn prepare(
            &self,
            selection: Option<&str>,
            sample_rate: u32,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Option<Box<acacia_audio_spatial::spatial::renderers::PreparedSpatializers>>, AudioError> {
            let Some(name) = selection.or(self.default_name()) else {
                return Ok(None);
            };
            acacia_audio_spatial::spatial::renderers::PreparedSpatializers::new(|| self.prepare_one(name, sample_rate, memory), memory)
                .map(|mut prepared| {
                    prepared.set_builtin(
                        match name {
                            "panning" => Some(Spatializer::Panning),
                            "hrtf" => Some(Spatializer::Hrtf),
                            _ => None,
                        },
                        sample_rate,
                    );
                    Some(prepared)
                })
        }
    }

    fn prepare_one(
        &self,
        name: &str,
        sample_rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Box<dyn HrtfSpatializer>, AudioError> {
        match name {
            "panning" => hrtf::build(Spatializer::Panning, sample_rate, memory),
            #[cfg(feature = "hrtf")]
            "hrtf" => hrtf::build(Spatializer::Hrtf, sample_rate, memory),
            _ => match self
                .factories
                .iter()
                .find(|entry| entry.name() == name)
                .ok_or_else(|| unknown(name))?
            {
                Factory::Rust { create, .. } => create(sample_rate),
                Factory::Native(_, factory) => factory.create(sample_rate, memory),
            },
        }
    }
}

fn unknown(_name: &str) -> AudioError {
    AudioError::InvalidParameter {
        name: "spatializer",
        reason: "must name a registered spatializer with its build feature enabled",
    }
}

impl AudioState {
    /// Register a factory on the game side. Each play owns a fresh renderer at
    /// the actual output rate; its process/reset methods must be allocation-free.
    pub fn register_spatializer(
        &mut self,
        name: impl AsRef<str>,
        factory: impl Fn(u32) -> Result<Box<dyn HrtfSpatializer>, AudioError> + Send + Sync + 'static,
    ) -> Result<(), AudioError> {
        let name = name.as_ref();
        validate_name(name)?;
        let existing = self
            .spatializers
            .factories
            .iter()
            .position(|entry| entry.name() == name);
        if existing
            .is_some_and(|index| matches!(self.spatializers.factories[index], Factory::Native(..)))
        {
            return Err(AudioError::InvalidParameter {
                name: "spatializer",
                reason: "unregister the native processor before replacing its spatializer",
            });
        }
        let memory = self.memory();
        let build = || {
            let bytes = name
                .len()
                .checked_add(std::mem::size_of_val(&factory))
                .ok_or(AudioError::InvalidParameter {
                    name: "spatializer storage",
                    reason: "size exceeds the addressable range",
                })?;
            let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
            Ok(Factory::Rust {
                name: name.into(),
                create: Box::new(factory),
                _storage: storage,
            })
        };
        if let Some(index) = existing {
            self.spatializers.factories[index] = build()?;
        } else {
            let index = self.spatializers.factories.len();
            self.spatializers
                .factories
                .try_insert_with(index, &memory, build)?;
        }
        Ok(())
    }

    pub(crate) fn validate_native_spatializer_name(&self, name: &str) -> Result<(), AudioError> {
        validate_name(name)?;
        if self
            .spatializers
            .factories
            .iter()
            .any(|entry| entry.name() == name)
        {
            return Err(AudioError::InvalidParameter {
                name: "spatializer",
                reason: "spatializer name is already registered",
            });
        }
        Ok(())
    }

    pub(crate) fn prepare_native_spatializers(
        &mut self,
        count: usize,
    ) -> Result<PreparedNativeSpatializers<'_>, AudioError> {
        let memory = self.memory();
        let index = self.spatializers.factories.len();
        let insertion = self
            .spatializers
            .factories
            .prepare_insert(index, count, &memory)?;
        Ok(PreparedNativeSpatializers { insertion, count })
    }

    pub(crate) fn remove_native_spatializer(&mut self, id: AudioProcessorId, name: &str) {
        let index = self.spatializers.factories.iter().position(|entry| {
            matches!(entry, Factory::Native(current, factory) if *current == id && factory.name() == name)
        });
        if let Some(index) = index {
            self.spatializers.factories.remove(index);
            if self.spatializers.default_name() == Some(name) {
                self.spatializers.default = None;
            }
        }
    }
    test_access! {

        pub(crate) fn has_native_spatializer(&self, id: AudioProcessorId, name: &str) -> bool {
            self.spatializers.factories.iter().any(|entry| {
                matches!(entry, Factory::Native(current, factory) if *current == id && factory.name() == name)
            })
        }
    }

    /// Select the default for subsequent spatial voices. None uses AudioConfig.
    pub fn set_default_spatializer(&mut self, name: Option<&str>) -> Result<(), AudioError> {
        let prepared = if let Some(name) = name {
            if !self.spatializers.contains(name) {
                return Err(unknown(name));
            }
            let storage = self
                .memory()
                .reserve(AudioMemoryCategory::Dsp, name.len() as u64)?;
            Some(DefaultName {
                name: name.into(),
                _storage: storage,
            })
        } else {
            None
        };
        self.spatializers.default = prepared;
        Ok(())
    }
}
test_access! {

fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.trim().is_empty()
        || name.len() > 256
        || name.contains('\0')
        || name == "panning"
        || name == "hrtf"
    {
        Err(AudioError::InvalidParameter {
            name: "spatializer",
            reason: "name must contain 1..256 bytes without NUL and cannot replace a built-in",
        })
    } else {
        Ok(())
    }
}
}

#[cfg(test)]
#[path = "../tests/state_spatializers.rs"]
pub(crate) mod tests;

impl acacia_audio_clock::ports::SpatializerInsertion<AudioProcessorId, AudioProcessor>
    for PreparedNativeSpatializers<'_>
{
    fn commit(self, entries: &[(AudioProcessorId, AudioProcessor)]) {
        self.commit(entries)
    }
}
impl acacia_audio_clock::ports::SpatializerHost<AudioProcessorId, AudioProcessor> for AudioState {
    type Insertion<'a> = PreparedNativeSpatializers<'a>;
    fn memory(&self) -> acacia_audio_core::AudioMemory {
        self.memory()
    }
    fn validate_native_spatializer_name(&self, name: &str) -> Result<(), AudioError> {
        self.validate_native_spatializer_name(name)
    }
    fn prepare_native_spatializers(
        &mut self,
        count: usize,
    ) -> Result<Self::Insertion<'_>, AudioError> {
        self.prepare_native_spatializers(count)
    }
    fn has_native_spatializer(&self, id: AudioProcessorId, name: &str) -> bool {
        self.has_native_spatializer(id, name)
    }
    fn remove_native_spatializer(&mut self, id: AudioProcessorId, name: &str) {
        self.remove_native_spatializer(id, name)
    }
}
