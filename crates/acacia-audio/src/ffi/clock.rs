use crate::{AudioClock, BeatClock, DspClock, Quantization};
pub use acacia_scripting_core::FfiAudioQuantization;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_resource, read_resource_optional, write_resource};

pub(super) fn quantization(kind: u8, multiple: u8) -> Result<Quantization, StatusCode> {
    match kind {
        0 => Ok(Quantization::Immediate),
        1 => Ok(Quantization::NextBeat),
        2 => Ok(Quantization::NextHalfBeat),
        3 => Ok(Quantization::NextBar),
        4 if multiple > 0 => Ok(Quantization::NextBeatMultiple(multiple)),
        5 => Ok(Quantization::NextWholeNote),
        6 => Ok(Quantization::NextHalfNote),
        7 => Ok(Quantization::NextQuarterNote),
        8 => Ok(Quantization::NextEighthNote),
        9 => Ok(Quantization::NextSixteenthNote),
        10 => Ok(Quantization::NextThirtySecondNote),
        11 => Ok(Quantization::NextDottedWholeNote),
        12 => Ok(Quantization::NextDottedHalfNote),
        13 => Ok(Quantization::NextDottedQuarterNote),
        14 => Ok(Quantization::NextDottedEighthNote),
        15 => Ok(Quantization::NextDottedSixteenthNote),
        16 => Ok(Quantization::NextDottedThirtySecondNote),
        17 => Ok(Quantization::NextWholeNoteTriplet),
        18 => Ok(Quantization::NextHalfNoteTriplet),
        19 => Ok(Quantization::NextQuarterNoteTriplet),
        20 => Ok(Quantization::NextEighthNoteTriplet),
        21 => Ok(Quantization::NextSixteenthNoteTriplet),
        22 => Ok(Quantization::NextThirtySecondNoteTriplet),
        23 => Ok(Quantization::NextTick),
        24 if multiple > 0 => Ok(Quantization::NextNoteDivision(multiple)),
        _ => Err(super::value::invalid(
            "invalid quantization or zero beat multiple",
        )),
    }
}

fn read<T>(operation: impl FnOnce(&BeatClock) -> T) -> Result<T, StatusCode> {
    match read_resource_optional::<BeatClock, _>(operation) {
        Some(Some(value)) => Ok(value),
        _ => {
            set_last_error("BeatClock resource or world not found");
            Err(StatusCode::InternalError)
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_bpm() -> f64 {
    read(BeatClock::bpm).unwrap_or(f64::NAN)
}

/// Musical ticks per quarter note, or 0 when no beat clock is bound.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_ticks_per_quarter_note() -> u16 {
    read(BeatClock::ticks_per_quarter_note).unwrap_or(0)
}

/// Sets the nonzero musical tick resolution used by NextTick quantization.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_set_ticks_per_quarter_note(ticks: u16) -> StatusCode {
    if ticks == 0 {
        return super::value::invalid("tick resolution must be nonzero");
    }
    change(|clock| {
        clock
            .set_ticks_per_quarter_note(ticks)
            .expect("validated nonzero tick resolution");
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_set_bpm(bpm: f64) -> StatusCode {
    if !bpm.is_finite() || bpm <= 0.0 {
        return super::value::invalid("BPM must be positive and finite");
    }
    match write_resource::<BeatClock, _>(|clock| {
        if bpm > f64::from(clock.sample_rate()) * 30.0 {
            return super::value::invalid("a half-beat must span at least one output sample");
        }
        clock
            .set_bpm(bpm)
            .map_or_else(super::status_from_audio_error, |()| StatusCode::Ok)
    }) {
        Ok(status) => status,
        Err(_) => {
            set_last_error("BeatClock resource or world not found");
            StatusCode::InternalError
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_signature() -> u16 {
    read(|clock| {
        let (numerator, denominator) = clock.signature();
        u16::from(numerator) | (u16::from(denominator) << 8)
    })
    .unwrap_or(0)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_set_signature(numerator: u8, denominator: u8) -> StatusCode {
    if numerator == 0 || denominator == 0 {
        return super::value::invalid("time signature components must be nonzero");
    }
    match write_resource::<BeatClock, _>(|clock| clock.set_signature(numerator, denominator)) {
        Ok(()) => StatusCode::Ok,
        Err(_) => {
            set_last_error("BeatClock resource or world not found");
            StatusCode::InternalError
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_beat() -> f64 {
    read(BeatClock::beat).unwrap_or(f64::NAN)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_bar() -> u32 {
    read(BeatClock::bar).unwrap_or(0)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_quantize(
    kind: u8,
    multiple: u8,
    sample: Out<'_, u64>,
    seconds: Out<'_, f64>,
) -> StatusCode {
    if sample.is_null() {
        return report("sample", ArgError::Null { len: None });
    }
    if seconds.is_null() {
        return report("seconds", ArgError::Null { len: None });
    }
    let quantization = match quantization(kind, multiple) {
        Ok(value) => value,
        Err(status) => return status,
    };
    match read(|clock| {
        let sample = clock.quantize(quantization);
        (sample, sample as f64 / f64::from(clock.sample_rate()))
    }) {
        Ok((at, time)) => {
            sample.write(at);
            seconds.write(time);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

fn change(operation: impl FnOnce(&mut BeatClock)) -> StatusCode {
    match write_resource::<BeatClock, _>(operation) {
        Ok(()) => StatusCode::Ok,
        Err(status) => {
            set_last_error("BeatClock resource or world not found");
            status
        }
    }
}

/// Subscribe to the same origin-anchored musical grid used by quantize.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_subscribe_subdivision(kind: u8, multiple: u8) -> StatusCode {
    let value = match quantization(kind, multiple) {
        Ok(Quantization::Immediate) => {
            return super::value::invalid("subdivision requires a musical grid");
        }
        Ok(value) => value,
        Err(status) => return status,
    };
    change(|clock| {
        clock
            .subscribe_subdivision(value)
            .expect("validated musical grid")
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_unsubscribe_subdivision(kind: u8, multiple: u8) -> StatusCode {
    let value = match quantization(kind, multiple) {
        Ok(value) => value,
        Err(status) => return status,
    };
    change(|clock| clock.unsubscribe_subdivision(value))
}

/// Returns the subscribed grid count, writing only when capacity holds all.
/// # Safety
/// `out` must be null or point to at least `capacity` writable elements.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_clock_get_subdivisions(
    out: *mut FfiAudioQuantization,
    capacity: i32,
) -> i32 {
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // elements, as this export's contract states.
    let out = match unsafe { abi::query_out_slice(out, capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out", err);
            return -1;
        }
    };
    read(|clock| {
        let values: Vec<_> = clock
            .subdivisions()
            .iter()
            .copied()
            .map(ffi_quantization)
            .collect();
        abi::copy_exact(out, &values).required as i32
    })
    .unwrap_or(-1)
}

/// Original clock notices omitted by bounded catch-up, before queue fan-out.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_dropped_notices(out: Out<'_, u64>) -> StatusCode {
    super::value::write(
        out,
        super::event::read(|events| Ok(events.dropped_clock_notices())),
    )
}

pub(super) fn ffi_quantization(value: Quantization) -> FfiAudioQuantization {
    let (kind, multiple) = match value {
        Quantization::Immediate => (0, 1),
        Quantization::NextBeat => (1, 1),
        Quantization::NextHalfBeat => (2, 1),
        Quantization::NextBar => (3, 1),
        Quantization::NextBeatMultiple(value) => (4, value),
        Quantization::NextWholeNote => (5, 1),
        Quantization::NextHalfNote => (6, 1),
        Quantization::NextQuarterNote => (7, 1),
        Quantization::NextEighthNote => (8, 1),
        Quantization::NextSixteenthNote => (9, 1),
        Quantization::NextThirtySecondNote => (10, 1),
        Quantization::NextDottedWholeNote => (11, 1),
        Quantization::NextDottedHalfNote => (12, 1),
        Quantization::NextDottedQuarterNote => (13, 1),
        Quantization::NextDottedEighthNote => (14, 1),
        Quantization::NextDottedSixteenthNote => (15, 1),
        Quantization::NextDottedThirtySecondNote => (16, 1),
        Quantization::NextWholeNoteTriplet => (17, 1),
        Quantization::NextHalfNoteTriplet => (18, 1),
        Quantization::NextQuarterNoteTriplet => (19, 1),
        Quantization::NextEighthNoteTriplet => (20, 1),
        Quantization::NextSixteenthNoteTriplet => (21, 1),
        Quantization::NextThirtySecondNoteTriplet => (22, 1),
        Quantization::NextTick => (23, 1),
        Quantization::NextNoteDivision(value) => (24, value),
    };
    FfiAudioQuantization { kind, multiple }
}

fn read_dsp<T>(operation: impl FnOnce(&DspClock) -> T) -> Result<T, StatusCode> {
    read_resource::<AudioClock, _>(|clock| operation(&clock.0)).inspect_err(|_| {
        set_last_error("AudioClock resource or world not found");
    })
}

/// The estimated frames between a sample the mixer renders now and the
/// device playing it; zero without an output stream.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_output_latency_frames(out: Out<'_, u64>) -> StatusCode {
    super::value::write(out, read_dsp(DspClock::output_latency_frames))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_output_latency_seconds() -> f64 {
    read_dsp(DspClock::output_latency_seconds).unwrap_or(f64::NAN)
}
