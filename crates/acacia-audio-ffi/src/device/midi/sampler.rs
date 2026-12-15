use super::*;
use crate::device::options::FfiAudioPlayOptions;
use crate::device::playback_common::Playback;
use crate::device::voice::with_audio_state_mut;
use crate::ffi_types::FfiAudioPreset;
use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions, FfiAudioMixMatrix,
    FfiMidiSamplerOptions, FfiMidiSamplerStatus,
};
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_scripting_core::abi::In;
use acacia_scripting_core::ffi::access::read_resource;
use types::{resolve_sampler_options, sampler_options_info, sampler_status_info};

pub mod types;

/// Start a sample-bank voice with optional spatial placement in `options` and return its voice id.
/// Timeline zero selects live MIDI input without a file; `bank` must be a live bank handle.
///
/// # Safety
///
/// `spatializer_ptr` points to `spatializer_len` readable bytes, or
/// `spatializer_len` is 0. A non-null `preset` has nested arrays that are null
/// or point to readable storage for their declared counts. `markers_ptr`
/// points to `markers_len` readable floats, or `markers_len` is 0.
/// A non-null `concurrency` has a group array that is null or points to
/// `group_count` readable groups, each naming `length` readable bytes.
/// A non-null `mix_matrix` has gains that are null or point to
/// `gain_count` readable floats.
/// `curve_ptr` points to `curve_len` readable attenuation points, or
/// `curve_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_play_midi(
    bank: u64,
    timeline: u64,
    sampler: In<'_, FfiMidiSamplerOptions>,
    options: In<'_, FfiAudioPlayOptions>,
    spatializer_ptr: *const u8,
    spatializer_len: u32,
    preset: In<'_, FfiAudioPreset>,
    markers_ptr: *const f32,
    markers_len: u32,
    concurrency: In<'_, FfiAudioConcurrencyOptions>,
    mix_matrix: In<'_, FfiAudioMixMatrix>,
    ambisonic: In<'_, FfiAudioAmbisonicOptions>,
    curve_ptr: *const FfiAudioAttenuationPoint,
    curve_len: u32,
    out: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let playback = Playback {
            options,
            spatializer_ptr,
            spatializer_len,
            preset,
            markers_ptr,
            markers_len,
            concurrency,
            mix_matrix,
            ambisonic,
            curve_ptr,
            curve_len,
        };
        let prepared = (|| {
            let sampler = abi::required(sampler).map_err(|err| report("sampler", err))?;
            let sampler = resolve_sampler_options(*sampler)?;
            let out = value::output(out)?;
            let bank = bank::bank(bank)?;
            let timeline = (timeline != 0)
                .then(|| file::timeline(timeline, |value| Ok(value.clone())))
                .transpose()?;
            // SAFETY: the caller passes `playback` as this function's contract states.
            let prepared = unsafe { playback.prepare() }?;
            let placement = prepared.resolve_placement()?;
            let memory = read_resource::<AudioState, _>(AudioState::memory)?;
            let options = prepared
                .into_options(placement, &memory)
                .map_err(status_from_audio_error)?;
            Ok::<_, StatusCode>((sampler, out, bank, timeline, options))
        })();
        let (sampler, out, bank, timeline, options) = match prepared {
            Ok(prepared) => prepared,
            Err(status) => return status,
        };
        with_audio_state_mut(|audio| {
            let voice = audio.play_midi(&bank, timeline.as_ref(), sampler, &options)?;
            out.write(voice.0);
            Ok(())
        })
    })
}

/// Write a MIDI voice's accepted sampler configuration to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_midi_sampler(voice: u32, out: Out<'_, FfiMidiSamplerOptions>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = read_resource::<AudioState, _>(|audio| audio.midi_sampler(VoiceId(voice)))
            .and_then(|value| value.map(sampler_options_info).map_err(status_from_audio_error));
        value::write(out, result)
    })
}

/// Write a monitor handle for a MIDI voice to `out`. Release it with
/// `acacia_audio_midi_release`; it remains readable after the voice ends.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_midi_monitor_create(voice: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = read_resource::<AudioState, _>(|audio| audio.midi_sampler_monitor(VoiceId(voice)))
            .and_then(|value| value.map_err(status_from_audio_error))
            .and_then(|value| insert(Entry::SamplerMonitor(value)));
        value::write(out, result)
    })
}

/// Write the latest status a sampler monitor observed to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_monitor_read(id: u64, out: Out<'_, FfiMidiSamplerStatus>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = change(id, |entry| {
            let Entry::SamplerMonitor(monitor) = entry else {
                return Err(value::invalid("MIDI handle is not a sampler monitor"));
            };
            Ok(sampler_status_info(monitor.read()))
        });
        value::write(out, result)
    })
}

/// Queue one complete MIDI message on a sampler voice at the scheduled time.
///
/// # Safety
///
/// `data` must hold `length` readable bytes, or be null for zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_voice_send_midi(
    voice: u32,
    time_kind: u8,
    time: u64,
    data: *const u8,
    length: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `data` as `length` readable bytes, or a zero
        // length.
        let bytes = match message_bytes(unsafe { abi::slice(data, length) }) {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let at = match crate::device::schedule::resolve(time_kind, time) {
            Ok(at) => at,
            Err(error) => return status_from_audio_error(error),
        };
        with_audio_state_mut(|audio| audio.send_midi_bytes(VoiceId(voice), bytes, at))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_clear_midi_messages(voice: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| with_audio_state_mut(|audio| audio.clear_midi_messages(VoiceId(voice))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_midi_looping(voice: u32, looping: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if looping > 1 {
            return value::invalid("MIDI looping must be 0 or 1");
        }
        with_audio_state_mut(|audio| audio.set_midi_looping(VoiceId(voice), looping != 0))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_seek_midi(voice: u32, frame: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| with_audio_state_mut(|audio| audio.seek_midi(VoiceId(voice), frame)))
}
