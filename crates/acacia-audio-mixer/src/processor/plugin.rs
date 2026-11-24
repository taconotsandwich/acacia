use super::AudioProcessor;
use super::AudioProcessorId;
use super::registry::AudioProcessorRegistry;
use acacia_audio_clock::ports::{ControlHost, SpatializerHost};
use acacia_audio_core::AudioError;
use acacia_audio_dsp::NativeDspFactoryInternal;
use acacia_audio_dsp::NativeSpatializerFactoryInternal;
use acacia_audio_dsp::processor::invalid;
use std::path::{Path, PathBuf};

#[cfg(not(target_arch = "wasm32"))]
#[cfg(feature = "test-support")]
pub mod native;
#[cfg(not(target_arch = "wasm32"))]
#[cfg(not(feature = "test-support"))]
mod native;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct AudioPluginId(pub u64);

pub struct AudioPlugin {
    name: String,
    path: PathBuf,
    processors: acacia_audio_core::memory::buffer::DspBuffer<(AudioProcessorId, AudioProcessor)>,
    _metadata: [acacia_audio_core::memory::MemoryReservation; 2],
}

impl AudioPlugin {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn processors(&self) -> impl ExactSizeIterator<Item = AudioProcessorId> + '_ {
        self.processors.iter().map(|(id, _)| *id)
    }
}

impl<H: ControlHost> AudioProcessorRegistry<H> {
    pub fn plugins(&self) -> impl ExactSizeIterator<Item = (AudioPluginId, &AudioPlugin)> {
        self.plugins.iter().map(|(id, plugin)| (*id, plugin))
    }

    pub fn plugin(&self, id: AudioPluginId) -> Result<&AudioPlugin, AudioError> {
        self.plugins
            .iter()
            .find(|(current, _)| *current == id)
            .map(|(_, plugin)| plugin)
            .ok_or_else(|| invalid("unknown or unloaded audio plugin"))
    }

    /// Load an explicitly selected library and publish all its factories atomically.
    ///
    /// # Safety
    /// Loading executes native library initializers. The selected library and its
    /// callbacks must satisfy the processor SDK's pointer and lifetime contracts.
    pub unsafe fn load_plugin(
        &mut self,
        audio: &mut H::State,
        path: &Path,
    ) -> Result<AudioPluginId, AudioError>
    where
        H::State: SpatializerHost<AudioProcessorId, AudioProcessor>,
    {
        #[cfg(not(target_arch = "wasm32"))]
        {
            // SAFETY: the caller selects a library obeying the SDK contract, as
            // this function's contract states.
            unsafe { native::load(self, audio, path) }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (audio, path);
            Err(invalid(
                "native audio plugin loading is unavailable on Wasm",
            ))
        }
    }

    /// Refuse unload while any instance, prepared command or external factory
    /// lease remains. Successful unload removes all remaining registrations.
    pub fn unload_plugin(
        &mut self,
        audio: &mut H::State,
        id: AudioPluginId,
    ) -> Result<(), AudioError>
    where
        H::State: SpatializerHost<AudioProcessorId, AudioProcessor>,
    {
        self.take_plugin(audio, id).map(drop)
    }
}

pub trait AudioProcessorRegistryInternal: Sized {
    type Host: ControlHost;
    fn take_plugin(
        &mut self,
        audio: &mut <Self::Host as ControlHost>::State,
        id: AudioPluginId,
    ) -> Result<AudioPlugin, AudioError>
    where
        <Self::Host as ControlHost>::State: SpatializerHost<AudioProcessorId, AudioProcessor>;
}

impl<H: ControlHost> AudioProcessorRegistryInternal for AudioProcessorRegistry<H> {
    type Host = H;
    fn take_plugin(
        &mut self,
        audio: &mut H::State,
        id: AudioPluginId,
    ) -> Result<AudioPlugin, AudioError>
    where
        H::State: SpatializerHost<AudioProcessorId, AudioProcessor>,
    {
        let plugin = self.plugin(id)?;
        for (processor_id, processor) in &plugin.processors {
            let registered = usize::from(
                self.entries
                    .iter()
                    .any(|(current, _)| current == processor_id),
            );
            let busy = match processor {
                AudioProcessor::Dsp(factory) => factory.in_use(1 + registered),
                AudioProcessor::Spatializer(factory) => factory.in_use(
                    1 + registered
                        + usize::from(audio.has_native_spatializer(*processor_id, factory.name())),
                ),
            };
            if busy {
                return Err(invalid(
                    "audio plugin is in use by an instance or factory lease; reclaim it before unloading",
                ));
            }
        }
        let index = self
            .plugins
            .iter()
            .position(|(current, _)| *current == id)
            .expect("plugin was validated");
        let plugin = self.plugins.remove(index).1;
        for (processor_id, _) in &plugin.processors {
            if self
                .entries
                .iter()
                .any(|(current, _)| current == processor_id)
            {
                // The plugin's lease keeps callbacks loaded until this value is
                // dropped, after the FFI caller releases its world guards.
                drop(
                    self.unregister(audio, *processor_id)
                        .expect("registration exists"),
                );
            }
        }
        Ok(plugin)
    }
}
