use super::*;
use crate::processor::{NativeDspFactory, NativeSpatializerFactory, sdk, validate_name};
use acacia_dylib::{DynamicLibrary, format_error_chain};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

struct Entry {
    name: String,
    dsp: sdk::FfiAudioPluginCreateDsp,
    spatializer: sdk::FfiAudioPluginCreateSpatializer,
}

/// # Safety
/// `pointer` must be null or readable for `length` bytes.
unsafe fn name(pointer: *const u8, length: u32) -> Result<String, AudioError> {
    if pointer.is_null() || length == 0 || length > 256 {
        return Err(invalid("invalid audio plugin name buffer"));
    }
    // SAFETY: the pointer is non-null and the caller passes it readable for
    // `length` bytes, as this function's contract states.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length as usize) };
    let name =
        std::str::from_utf8(bytes).map_err(|_| invalid("audio plugin names must be UTF-8"))?;
    validate_name(name)?;
    Ok(name.into())
}

/// # Safety
/// The library's descriptor symbol, when present, must hold a pointer to a
/// readable `FfiAudioPluginDescriptor` whose name and processor table pointers
/// are readable for their stated lengths.
unsafe fn manifest(library: &DynamicLibrary) -> Result<(String, Vec<Entry>), AudioError> {
    // SAFETY: the SDK exports the descriptor symbol as a pointer, as this
    // function's contract states; the copied pointer is read only while
    // `library` stays loaded.
    let pointer = unsafe {
        library.symbol_value::<*const sdk::FfiAudioPluginDescriptor>(
            sdk::AUDIO_PLUGIN_DESCRIPTOR_SYMBOL,
        )
    }
    .map_err(|error| {
        std::io::Error::other(format!(
            "audio plugin descriptor symbol: {}",
            format_error_chain(&error)
        ))
    })?;
    if pointer.is_null() {
        return Err(invalid("audio plugin descriptor is null"));
    }
    // Read only the common header before trusting the remainder of the layout.
    // SAFETY: the non-null descriptor is readable, as this function's contract
    // states, and every descriptor begins with two `u32` header fields.
    let header = unsafe { pointer.cast::<[u32; 2]>().read_unaligned() };
    if header[0] != sdk::AUDIO_PROCESSOR_ABI_VERSION
        || header[1] as usize != std::mem::size_of::<sdk::FfiAudioPluginDescriptor>()
    {
        return Err(invalid(
            "audio plugin ABI version or descriptor size mismatch",
        ));
    }
    // SAFETY: the header confirms the full descriptor layout, which the
    // caller passes readable, as this function's contract states.
    let descriptor = unsafe { pointer.read_unaligned() };
    // SAFETY: the descriptor's name is readable for `name_len` bytes, as this
    // function's contract states.
    let title = unsafe { name(descriptor.name, descriptor.name_len)? };
    if descriptor.processor_count == 0
        || descriptor.processor_count > 64
        || descriptor.processors.is_null()
        || !(descriptor.processors as usize)
            .is_multiple_of(std::mem::align_of::<sdk::FfiAudioPluginProcessor>())
    {
        return Err(invalid(
            "audio plugin must expose an aligned table of 1..64 processors",
        ));
    }
    // SAFETY: the table is non-null, aligned and readable for
    // `processor_count` entries, as this function's contract states.
    let processors = unsafe {
        std::slice::from_raw_parts(descriptor.processors, descriptor.processor_count as usize)
    };
    let mut names = HashSet::new();
    let mut entries = Vec::with_capacity(processors.len());
    for entry in processors {
        // SAFETY: each entry's name is readable for `name_len` bytes, as this
        // function's contract states.
        let name = unsafe { name(entry.name, entry.name_len)? };
        if !names.insert(name.clone()) {
            return Err(invalid("duplicate processor name in audio plugin"));
        }
        if entry.create_dsp.is_some() == entry.create_spatializer.is_some() {
            return Err(invalid(
                "audio plugin processor must have exactly one factory callback",
            ));
        }
        entries.push(Entry {
            name,
            dsp: entry.create_dsp,
            spatializer: entry.create_spatializer,
        });
    }
    Ok((title, entries))
}

/// # Safety
/// The entry's factory callback must come from `library` and write a
/// descriptor obeying the processor SDK contract.
unsafe fn factory(
    entry: &Entry,
    library: &Arc<DynamicLibrary>,
    memory: &crate::AudioMemory,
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

/// # Safety
/// Loading runs the library's initializers. The library and its callbacks
/// must satisfy the processor SDK's pointer and lifetime contracts.
pub(super) unsafe fn load(
    registry: &mut AudioProcessors,
    audio: &mut AudioState,
    path: &Path,
) -> Result<AudioPluginId, AudioError> {
    let path = path.canonicalize()?;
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
    let library = unsafe { DynamicLibrary::load(&path) }.map_err(|error| {
        std::io::Error::other(format!(
            "load audio plugin {}: {}",
            path.display(),
            format_error_chain(&error)
        ))
    })?;
    let library = Arc::new(library);
    // SAFETY: the library obeys the SDK manifest contract, as this function's
    // contract states.
    let (name, entries) = unsafe { manifest(&library)? };
    if registry
        .plugins
        .iter()
        .map(|(_, plugin)| plugin)
        .any(|plugin| plugin.name == name)
    {
        return Err(invalid("audio plugin name is already loaded"));
    }
    let mut ids = Vec::with_capacity(entries.len());
    for entry in &entries {
        if entry.spatializer.is_some() {
            audio.validate_native_spatializer_name(&entry.name)?;
        }
        ids.push(registry.reserve_id(&entry.name)?);
    }
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = AudioPluginId(
        NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| invalid("audio plugin id space exhausted"))?,
    );
    let memory = audio.memory();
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
    let mut entries = ids.into_iter().zip(entries);
    let processors = crate::memory::buffer::DspBuffer::try_from_fn(count, &memory, |_| {
        let (id, entry) = entries.next().expect("validated plugin processor count");
        // SAFETY: each factory comes from the validated manifest of `library`,
        // whose callbacks obey the SDK contract, as this function's contract
        // states.
        Ok((id, unsafe { factory(&entry, &library, &memory)? }))
    })?;
    // Publish only after every table and processor has been admitted and prepared.
    spatializers.commit(&processors);
    processor_slots.commit(processors.iter().cloned());
    plugin_slot.commit(std::iter::once((
        id,
        AudioPlugin {
            name,
            path,
            processors,
        },
    )));
    Ok(id)
}
