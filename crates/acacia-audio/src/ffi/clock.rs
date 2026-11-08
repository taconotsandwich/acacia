use crate::{BeatClock, Quantization};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource};

pub(super) fn quantization(kind: u8, multiple: u8) -> Result<Quantization, StatusCode> {
    match kind {
        0 => Ok(Quantization::Immediate),
        1 => Ok(Quantization::NextBeat),
        2 => Ok(Quantization::NextHalfBeat),
        3 => Ok(Quantization::NextBar),
        4 if multiple > 0 => Ok(Quantization::NextBeatMultiple(multiple)),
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

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_bpm() -> f64 {
    read(BeatClock::bpm).unwrap_or(f64::NAN)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_set_bpm(bpm: f64) -> StatusCode {
    if !bpm.is_finite() || bpm <= 0.0 {
        return super::value::invalid("BPM must be positive and finite");
    }
    match write_resource::<BeatClock, _>(|clock| {
        if bpm > f64::from(clock.sample_rate()) * 30.0 {
            return super::value::invalid("a half-beat must span at least one output sample");
        }
        clock.set_bpm(bpm);
        StatusCode::Ok
    }) {
        Ok(status) => status,
        Err(_) => {
            set_last_error("BeatClock resource or world not found");
            StatusCode::InternalError
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_signature() -> u16 {
    read(|clock| {
        let (numerator, denominator) = clock.signature();
        u16::from(numerator) | (u16::from(denominator) << 8)
    })
    .unwrap_or(0)
}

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

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_beat() -> f64 {
    read(BeatClock::beat).unwrap_or(f64::NAN)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_get_bar() -> u32 {
    read(BeatClock::bar).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clock_quantize(
    kind: u8,
    multiple: u8,
    sample: Out<'_, u64>,
    seconds: Out<'_, f64>,
) -> StatusCode {
    let sample = match required(sample) {
        Ok(sample) => sample,
        Err(err) => return report("sample", err),
    };
    let seconds = match required(seconds) {
        Ok(seconds) => seconds,
        Err(err) => return report("seconds", err),
    };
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
