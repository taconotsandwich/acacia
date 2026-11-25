use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer};
use acacia_audio_effects::validate_processor_name;
use std::ops::Deref;
test_access! {

pub(super) const MAX_PROCESSORS: usize = 64;
}

test_access! {

pub(super) struct Entry {
    pub name: String,
    pub dsp: sdk::FfiAudioPluginCreateDsp,
    pub spatializer: sdk::FfiAudioPluginCreateSpatializer,
}
}

#[derive(Clone, Copy)]
struct BorrowedEntry<'a> {
    name: &'a str,
    dsp: sdk::FfiAudioPluginCreateDsp,
    spatializer: sdk::FfiAudioPluginCreateSpatializer,
}
test_access! {

pub(super) struct Entries {
    values: DspBuffer<Entry>,
    _names: MemoryReservation,
}
}

impl Deref for Entries {
    type Target = [Entry];
    fn deref(&self) -> &[Entry] {
        &self.values
    }
}
test_access! {

pub(super) struct Manifest {
    pub name: String,
    pub entries: Entries,
    pub name_storage: MemoryReservation,
}
}

/// # Safety
/// `pointer` must be null or readable for `length` bytes for `'a`.
unsafe fn name<'a>(pointer: *const u8, length: u32) -> Result<&'a str, AudioError> {
    if pointer.is_null() || length == 0 || length > 256 {
        return Err(invalid("invalid audio plugin name buffer"));
    }
    // SAFETY: the pointer is non-null and the caller passes it readable for
    // `length` bytes, as this function's contract states.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length as usize) };
    let name =
        std::str::from_utf8(bytes).map_err(|_| invalid("audio plugin names must be UTF-8"))?;
    validate_processor_name(name)?;
    Ok(name)
}

/// # Safety
/// The library's descriptor symbol, when present, must hold a pointer to a
/// readable `FfiAudioPluginDescriptor` whose name and processor table pointers
/// are readable for their stated lengths.
pub(super) unsafe fn read(
    library: &DynamicLibrary,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<Manifest, AudioError> {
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
    // SAFETY: the non-null descriptor is readable, as this function's contract
    // states, and every descriptor begins with two `u32` header fields.
    let header = unsafe { pointer.cast::<[u32; 2]>().read_unaligned() };
    if header[0] != sdk::AUDIO_PROCESSOR_ABI_VERSION
        || header[1] as usize != size_of::<sdk::FfiAudioPluginDescriptor>()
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
        || descriptor.processor_count as usize > MAX_PROCESSORS
        || descriptor.processors.is_null()
        || !(descriptor.processors as usize)
            .is_multiple_of(align_of::<sdk::FfiAudioPluginProcessor>())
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
    let mut borrowed = [BorrowedEntry {
        name: "",
        dsp: None,
        spatializer: None,
    }; MAX_PROCESSORS];
    let mut name_bytes = 0;
    for (index, entry) in processors.iter().enumerate() {
        // SAFETY: each entry's name is readable for `name_len` bytes, as this
        // function's contract states.
        let name = unsafe { name(entry.name, entry.name_len)? };
        if borrowed[..index]
            .iter()
            .any(|existing| existing.name == name)
        {
            return Err(invalid("duplicate processor name in audio plugin"));
        }
        if entry.create_dsp.is_some() == entry.create_spatializer.is_some() {
            return Err(invalid(
                "audio plugin processor must have exactly one factory callback",
            ));
        }
        name_bytes += name.len();
        borrowed[index] = BorrowedEntry {
            name,
            dsp: entry.create_dsp,
            spatializer: entry.create_spatializer,
        };
    }
    let name_storage = memory.reserve(
        acacia_audio_core::AudioMemoryCategory::Dsp,
        title.len() as u64,
    )?;
    let names = memory.reserve(
        acacia_audio_core::AudioMemoryCategory::Dsp,
        name_bytes as u64,
    )?;
    let values = DspBuffer::try_from_fn(processors.len(), memory, |index| {
        let entry = &borrowed[index];
        Ok(Entry {
            name: entry.name.into(),
            dsp: entry.dsp,
            spatializer: entry.spatializer,
        })
    })?;
    Ok(Manifest {
        name: title.into(),
        entries: Entries {
            values,
            _names: names,
        },
        name_storage,
    })
}
