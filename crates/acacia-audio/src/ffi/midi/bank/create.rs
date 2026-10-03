use super::articulation::resolve_articulation;
use super::types::resolve_region;
use super::*;

/// Builds a bank from independently owned audio asset handles and flat
/// instrument, region and name arrays, and writes its handle to `out`. Inputs
/// are copied or shared before returning. A null `limits` uses the default
/// budgets.
///
/// # Safety
/// Each array must hold its count of readable items, or be null for a zero
/// count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_bank_create(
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
            return Err(value::invalid(
                "MIDI bank creation arrays exceed their budgets",
            ));
        }
        // SAFETY: the caller passes each array as readable for its count, as
        // this export's contract states.
        let samples =
            unsafe { abi::slice(samples, sample_count) }.map_err(|err| report("samples", err))?;
        // SAFETY: as for `samples`.
        let instruments = unsafe { abi::slice(instruments, instrument_count) }
            .map_err(|err| report("instruments", err))?;
        // SAFETY: as for `samples`.
        let regions =
            unsafe { abi::slice(regions, region_count) }.map_err(|err| report("regions", err))?;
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
                return Err(value::invalid(
                    "MIDI instrument region or name range is invalid",
                ));
            }
        }
        let clips = samples
            .iter()
            .map(|handle| {
                crate::ffi::clip::resolve_audio_clip_handle(*handle).map(|clip| (*clip).clone())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let definitions = instruments
            .iter()
            .map(|instrument| {
                let name =
                    &names[instrument.name_offset as usize..][..instrument.name_length as usize];
                let name = std::str::from_utf8(name)
                    .map_err(|_| value::invalid("MIDI instrument name must be UTF-8"))?
                    .to_owned();
                let regions = regions[instrument.first_region as usize..]
                    [..instrument.region_count as usize]
                    .iter()
                    .map(|region| resolve_region(*region))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(crate::MidiInstrument {
                    bank: instrument.bank,
                    program: instrument.program,
                    drums: flag(instrument.drums)?,
                    name,
                    regions,
                    articulation: resolve_articulation(instrument.articulation)?,
                })
            })
            .collect::<Result<Vec<_>, StatusCode>>()?;
        let bank =
            MidiSampleBank::new(clips, definitions, limits).map_err(status_from_audio_error)?;
        insert(Entry::Bank(bank))
    })();
    value::write(out, result)
}
