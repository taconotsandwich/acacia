use super::*;
use crate::ffi_types::{FfiMidiBankInfo, FfiMidiBankOptions, FfiMidiInstrument, FfiMidiRegion};
use acacia_audio_midi::{bank::MidiBankOptions, bank::MidiSampleBank};
use acacia_scripting_core::abi::{IdOut, In};
use types::{instrument_info, region_info, resolve_bank_options};

pub mod articulation;

pub mod create;

pub mod types;
pub use articulation::acacia_audio_midi_articulation_validate;
pub use create::acacia_audio_midi_bank_create;

pub(super) fn bank(id: u64) -> Result<MidiSampleBank, StatusCode> {
    change(id, |entry| {
        let Entry::Bank(bank) = entry else {
            return Err(value::invalid("MIDI handle is not a sample bank"));
        };
        Ok(bank.clone())
    })
}

fn flag(value: u8) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(value::invalid("MIDI boolean must be zero or one")),
    }
}

/// The budgets `limits` asks for, or the defaults when it is null.
fn options(limits: In<'_, FfiMidiBankOptions>) -> Result<MidiBankOptions, StatusCode> {
    limits.map_or_else(
        || Ok(MidiBankOptions::default()),
        |limits| resolve_bank_options(*limits),
    )
}

/// Loads a bounded DLS Level 1 bank from `data` and writes its handle to
/// `out`. A null `limits` uses the default budgets.
///
/// # Safety
/// `data` must hold `length` readable bytes, or be null for zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_bank_from_dls(
    memory: u64,
    data: *const u8,
    length: u32,
    limits: In<'_, FfiMidiBankOptions>,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = options(limits).and_then(|limits| {
            if length > limits.max_file_bytes {
                return Err(value::invalid("MIDI bank file byte budget exceeded"));
            }
            // SAFETY: the caller passes `data` as readable for `length` bytes, as
            // this export's contract states.
            let bytes = unsafe { abi::slice(data, length) }.map_err(|err| report("data", err))?;
            let memory = crate::device::memory::resolve(memory)?;
            let bank = MidiSampleBank::from_dls(&memory, bytes, limits).map_err(status_from_audio_error)?;
            insert(Entry::Bank(bank))
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_bank_info(id: u64, out: Out<'_, FfiMidiBankInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = bank(id).map(|bank| FfiMidiBankInfo {
            decoded_bytes: bank.decoded_bytes(),
            samples: bank.samples().len() as u32,
            instruments: bank.instruments().len() as u32,
        });
        value::write(out, result)
    })
}

/// Publishes an independently owned AudioClip asset sharing the bank's PCM
/// and writes its ID and handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_bank_sample(
    id: u64,
    index: u32,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let result = bank(id).and_then(|bank| {
            bank.samples()
                .get(index as usize)
                .cloned()
                .ok_or_else(|| value::invalid("MIDI sample index is out of range"))
        });
        match result {
            Ok(clip) => crate::device::clip::publish_audio_clip(clip, out_id, out_handle),
            Err(status) => status,
        }
    })
}

/// Writes the instrument's info to `out`. Read its name and regions with
/// their getters.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_bank_instrument(
    id: u64,
    index: u32,
    out: Out<'_, FfiMidiInstrument>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = bank(id).and_then(|bank| {
            bank.instruments()
                .get(index as usize)
                .map(instrument_info)
                .ok_or_else(|| value::invalid("MIDI instrument index is out of range"))
        });
        value::write(out, result)
    })
}

/// Writes the index of the instrument at the locale to `out`, or -1 when the
/// bank has none there.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_bank_find(
    id: u64,
    bank_number: u16,
    program: u8,
    drums: u8,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = (|| {
            if bank_number > 16_383 || program > 127 {
                return Err(value::invalid("MIDI instrument locale is out of range"));
            }
            let drums = flag(drums)?;
            let bank = bank(id)?;
            Ok(bank
                .instruments()
                .binary_search_by_key(&(drums, bank_number, program), |instrument| {
                    (instrument.drums, instrument.bank, instrument.program)
                })
                .map_or(-1, |index| index as i32))
        })();
        value::write(out, result)
    })
}

/// Returns the name's UTF-8 byte count, or -1 on error; a null `out` is a size
/// query, and a short `out` is left unchanged.
///
/// # Safety
/// A non-null `out` must hold `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_bank_instrument_name(
    id: u64,
    index: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        bank(id)
            .and_then(|bank| {
                let instrument = bank
                    .instruments()
                    .get(index as usize)
                    .ok_or_else(|| value::invalid("MIDI instrument index is out of range"))?;
                Ok(value::copy_text(&instrument.name, out))
            })
            .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_bank_region(
    id: u64,
    instrument: u32,
    index: u32,
    out: Out<'_, FfiMidiRegion>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = bank(id).and_then(|bank| {
            bank.instruments()
                .get(instrument as usize)
                .and_then(|instrument| instrument.regions.get(index as usize))
                .map(region_info)
                .ok_or_else(|| value::invalid("MIDI instrument or region index is out of range"))
        });
        value::write(out, result)
    })
}
