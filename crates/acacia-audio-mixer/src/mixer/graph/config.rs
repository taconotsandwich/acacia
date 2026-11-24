use acacia_audio_core::memory::AudioMemoryInternal;
use std::ops::Deref;

use crate::AudioConfig;
use acacia_audio_effects::DspEffectConfig;

use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[derive(Debug)]
pub struct PreparedConfig {
    config: AudioConfig,
    _storage: MemoryReservation,
}

impl PreparedConfig {
    pub fn new(config: &AudioConfig, memory: &AudioMemory) -> Result<Self, AudioError> {
        let mut bytes = MetadataBytes(0);
        bytes.count::<crate::BusConfig>(config.buses.len())?;
        bytes.count::<crate::config::VcaConfig>(config.vcas.len())?;
        bytes.count::<crate::config::SendConfig>(config.sends.len())?;
        bytes.effects(&config.master.effects)?;
        for bus in &config.buses {
            bytes.count::<u8>(bus.name.len())?;
            bytes.count::<u8>(bus.parent.as_ref().map_or(0, String::len))?;
            bytes.count::<u8>(bus.vca.as_ref().map_or(0, String::len))?;
            bytes.count::<u8>(bus.sidechain.as_ref().map_or(0, |duck| duck.key_bus.len()))?;
            bytes.effects(&bus.effects)?;
        }
        for vca in &config.vcas {
            bytes.count::<u8>(vca.name.len())?;
        }
        for send in &config.sends {
            bytes.count::<u8>(send.source.len())?;
            bytes.count::<u8>(send.target.len())?;
        }
        bytes.count::<u8>(config.output_device.as_ref().map_or(0, String::len))?;
        if let Some(speakers) = config
            .mix_layout
            .as_ref()
            .and_then(|layout| layout.speakers())
        {
            bytes.count::<acacia_audio_core::Speaker>(speakers.len())?;
        }
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes.0 as u64)?;
        Ok(Self {
            // The events hold the bus bindings and the concurrency groups. No
            // graph reads them.
            config: AudioConfig {
                bus_bindings: Default::default(),
                concurrency: Vec::new(),
                ..config.clone()
            },
            _storage: storage,
        })
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        self.config.sample_rate = sample_rate;
    }
}

impl Deref for PreparedConfig {
    type Target = AudioConfig;
    fn deref(&self) -> &AudioConfig {
        &self.config
    }
}

struct MetadataBytes(usize);

impl MetadataBytes {
    test_access! {
        fn count<T>(&mut self, count: usize) -> Result<(), AudioError> {
            self.0 = count
                .checked_mul(size_of::<T>())
                .and_then(|bytes| self.0.checked_add(bytes))
                .filter(|bytes| *bytes <= isize::MAX as usize)
                .ok_or(AudioError::InvalidParameter {
                    name: "graph configuration",
                    reason: "metadata exceeds the addressable range",
                })?;
            Ok(())
        }
    }

    test_access! {

        fn effects(&mut self, effects: &[DspEffectConfig]) -> Result<(), AudioError> {
            self.count::<DspEffectConfig>(effects.len())?;
            #[cfg(feature = "convolution")]
            for effect in effects {
                if let DspEffectConfig::ConvolutionReverb { ir, .. } = effect {
                    self.count::<u8>(ir.len())?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/graph_config_memory.rs"]
mod tests;
