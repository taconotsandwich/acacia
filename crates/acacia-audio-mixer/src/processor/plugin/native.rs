use super::*;
use acacia_audio_clock::ports::SpatializerInsertion;
use acacia_audio_clock::ports::{ControlHost, SpatializerHost};
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_dsp::NativeDspFactoryInternal;
use acacia_audio_dsp::NativeSpatializerFactoryInternal;
use acacia_audio_dsp::processor::NativeDspFactory;
use acacia_audio_dsp::processor::NativeSpatializerFactory;
use acacia_audio_dsp::processor::validate_name;
use acacia_audio_plugin_api as sdk;
use acacia_dylib::{DynamicLibrary, format_error_chain};
use manifest::{Entry, MAX_PROCESSORS, Manifest};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[cfg(feature = "test-support")]
pub mod manifest;
#[cfg(not(feature = "test-support"))]
mod manifest;

struct Library {
    handle: DynamicLibrary,
    _storage: MemoryReservation,
}

/// # Safety
/// The entry's factory callback must come from `library` and write a
/// descriptor obeying the processor SDK contract.
unsafe fn factory(
    entry: &Entry,
    library: &Arc<Library>,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<AudioProcessor, AudioError> {
    let owner: Arc<dyn Send + Sync> = library.clone();
    let (result, callbacks) = if let Some(create) = entry.dsp {
        let mut descriptor = sdk::FfiAudioDspDescriptor {
            processor: Default::default(),
            parameters: std::ptr::null(),
            parameter_count: 0,
        };
        // SAFETY: the plugin factory writes one descriptor into the writable
        // slot, as this function's contract states.
        let result = if unsafe { create(&mut descriptor) } == 1 {
            // SAFETY: the written descriptor obeys the SDK contract, and
            // `owner` keeps its code loaded for the factory's lifetime.
            unsafe { NativeDspFactory::with_owner(&entry.name, &descriptor, Some(owner), memory) }
                .map(AudioProcessor::Dsp)
        } else {
            Err(invalid("audio plugin DSP factory failed"))
        };
        (result, descriptor.processor)
    } else {
        let mut descriptor = sdk::FfiAudioSpatializerDescriptor {
            processor: Default::default(),
            set_direction: None,
        };
        // SAFETY: the plugin factory writes one descriptor into the writable
        // slot, as this function's contract states.
        let result = if unsafe { entry.spatializer.unwrap()(&mut descriptor) } == 1 {
            // SAFETY: the written descriptor obeys the SDK contract, and
            // `owner` keeps its code loaded for the factory's lifetime.
            unsafe {
                NativeSpatializerFactory::with_owner(&entry.name, &descriptor, Some(owner), memory)
            }
            .map(AudioProcessor::Spatializer)
        } else {
            Err(invalid("audio plugin spatializer factory failed"))
        };
        (result, descriptor.processor)
    };
    if result.is_err()
        && let Some(release) = callbacks.release_context
    {
        // SAFETY: a failed factory leaves its context owned here; the SDK
        // requires it to be releasable by its own `release_context`.
        unsafe { release(callbacks.context) };
    }
    result
}
test_access! {

/// # Safety
/// Loading runs the library's initializers. The library and its callbacks
/// must satisfy the processor SDK's pointer and lifetime contracts.
pub(super) unsafe fn load<H: ControlHost>(
    registry: &mut AudioProcessorRegistry<H>,
    audio: &mut H::State,
    path: &Path,
) -> Result<AudioPluginId, AudioError>
where
    H::State: SpatializerHost<AudioProcessorId, AudioProcessor>,
{
    let memory = audio.memory();
    let library_storage = memory.reserve(
        acacia_audio_core::AudioMemoryCategory::Dsp,
        arc_storage_bytes::<Library>() as u64,
    )?;
    let path = path.canonicalize()?;
    let path_storage = memory.reserve(
        acacia_audio_core::AudioMemoryCategory::Dsp,
        path.capacity() as u64,
    )?;
    if registry
        .plugins
        .iter()
        .map(|(_, plugin)| plugin)
        .any(|plugin| plugin.path == path)
    {
        return Err(invalid("audio plugin path is already loaded"));
    }
    // SAFETY: the caller selects a library that is safe to load, as this
    // function's contract states.
    let handle = unsafe { DynamicLibrary::load(&path) }.map_err(|error| {
        std::io::Error::other(format!(
            "load audio plugin {}: {}",
            path.display(),
            format_error_chain(&error)
        ))
    })?;
    let library = Arc::new(Library {
        handle,
        _storage: library_storage,
    });
    // SAFETY: the library obeys the SDK manifest contract, as this function's
    // contract states, and stays loaded while the manifest is read.
    let Manifest {
        name,
        entries,
        name_storage,
    } = unsafe { manifest::read(&library.handle, &memory)? };
    if registry
        .plugins
        .iter()
        .map(|(_, plugin)| plugin)
        .any(|plugin| plugin.name == name)
    {
        return Err(invalid("audio plugin name is already loaded"));
    }
    let mut ids = [AudioProcessorId(0); MAX_PROCESSORS];
    for (index, entry) in entries.iter().enumerate() {
        if entry.spatializer.is_some() {
            audio.validate_native_spatializer_name(&entry.name)?;
        }
        ids[index] = registry.reserve_id(&entry.name)?;
    }
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = AudioPluginId(
        NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| invalid("audio plugin id space exhausted"))?,
    );
    let count = entries.len();
    let native_count = entries
        .iter()
        .filter(|entry| entry.spatializer.is_some())
        .count();
    let plugin_index = registry.plugins.len();
    let processor_index = registry.entries.len();
    let plugin_slot = registry.plugins.prepare_insert(plugin_index, 1, &memory)?;
    let processor_slots = registry
        .entries
        .prepare_insert(processor_index, count, &memory)?;
    let spatializers = audio.prepare_native_spatializers(native_count)?;
    let processors =
        acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(count, &memory, |index| {
            // SAFETY: each factory comes from the validated manifest of `library`,
            // whose callbacks obey the SDK contract, as this function's contract
            // states.
            Ok((ids[index], unsafe {
                factory(&entries[index], &library, &memory)?
            }))
        })?;
    drop(entries);
    // Publish only after every table and processor has been admitted and prepared.
    spatializers.commit(&processors);
    processor_slots.commit(processors.iter().cloned());
    plugin_slot.commit(std::iter::once((
        id,
        AudioPlugin {
            name,
            path,
            processors,
            _metadata: [path_storage, name_storage],
        },
    )));
    Ok(id)
}
}
