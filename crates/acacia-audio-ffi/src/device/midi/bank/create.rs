use super::articulation::resolve_articulation;
use super::types::resolve_region;
use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_midi::MidiSampleBankInternal;

/// Builds a bank from independently owned audio asset handles and flat
/// instrument, region and name arrays, and writes its handle to `out`. Inputs
/// are copied or shared before returning. A null `limits` uses the default
/// budgets.
///
/// # Safety
/// Each array must hold its count of readable items, or be null for a zero
/// count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_bank_create(
    memory: u64,
    samples: *const u64,
    sample_count: u32,
    instruments: *const FfiMidiInstrument,
    instrument_count: u32,
    regions: *const FfiMidiRegion,
    region_count: u32,
    names: *const u8,
    name_bytes: u32,
    limits: In<'_, FfiMidiBankOptions>,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = (|| {
            let limits = options(limits)?;
            if sample_count == 0
                || sample_count > limits.max_samples
                || instrument_count == 0
                || instrument_count > limits.max_instruments
                || region_count > limits.max_regions
                || name_bytes > instrument_count * 4096
            {
                return Err(value::invalid("MIDI bank creation arrays exceed their budgets"));
            }
            // SAFETY: the caller passes each array as readable for its count, as
            // this export's contract states.
            let samples = unsafe { abi::slice(samples, sample_count) }.map_err(|err| report("samples", err))?;
            // SAFETY: as for `samples`.
            let instruments =
                unsafe { abi::slice(instruments, instrument_count) }.map_err(|err| report("instruments", err))?;
            // SAFETY: as for `samples`.
            let regions = unsafe { abi::slice(regions, region_count) }.map_err(|err| report("regions", err))?;
            // SAFETY: as for `samples`.
            let names = unsafe { abi::slice(names, name_bytes) }.map_err(|err| report("names", err))?;
            let mut total_regions = 0u32;
            for instrument in instruments {
                total_regions = total_regions
                    .checked_add(instrument.region_count)
                    .filter(|count| *count <= limits.max_regions)
                    .ok_or_else(|| value::invalid("MIDI bank expanded region budget exceeded"))?;
                if instrument.region_count == 0
                    || instrument
                        .first_region
                        .checked_add(instrument.region_count)
                        .is_none_or(|end| end > region_count)
                    || instrument.name_length > 4096
                    || instrument
                        .name_offset
                        .checked_add(instrument.name_length)
                        .is_none_or(|end| end > name_bytes)
                {
                    return Err(value::invalid("MIDI instrument region or name range is invalid"));
                }
            }
            let memory = crate::device::memory::resolve(memory)?;
            let name_capacity = instruments
                .iter()
                .map(|instrument| instrument.name_length as usize)
                .sum();
            let bytes = acacia_audio_midi::bank::storage_bytes(
                samples.len(),
                instruments.len(),
                total_regions as usize,
                name_capacity,
            )
            .map_err(status_from_audio_error)?;
            let storage = memory
                .reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes)
                .map_err(status_from_audio_error)?;
            let mut clips = Vec::with_capacity(samples.len());
            for handle in samples {
                let clip = crate::device::clip::resolve_audio_clip_handle(*handle)?;
                if !matches!(
                    *acacia_audio_core::engine::clip_data(&clip),
                    acacia_audio_core::AudioClipData::Buffer(_)
                ) {
                    return Err(value::invalid("sample banks require resident PCM"));
                }
                clips.push((*clip).clone());
            }
            let mut definitions = Vec::with_capacity(instruments.len());
            for instrument in instruments {
                let name = &names[instrument.name_offset as usize..][..instrument.name_length as usize];
                let name = std::str::from_utf8(name)
                    .map_err(|_| value::invalid("MIDI instrument name must be UTF-8"))?
                    .to_owned();
                let mut parsed = Vec::with_capacity(instrument.region_count as usize);
                for region in &regions[instrument.first_region as usize..][..instrument.region_count as usize] {
                    parsed.push(resolve_region(*region)?);
                }
                definitions.push(
                    acacia_audio_midi::bank::MidiInstrument::default()
                        .with_bank(instrument.bank)
                        .with_program(instrument.program)
                        .with_drums(flag(instrument.drums)?)
                        .with_name(name)
                        .with_regions(parsed)
                        .with_articulation(resolve_articulation(instrument.articulation)?),
                );
            }
            let bank = MidiSampleBank::prepared(&memory, clips, definitions, limits, storage)
                .map_err(status_from_audio_error)?;
            insert(Entry::Bank(bank))
        })();
        value::write(out, result)
    })
}
