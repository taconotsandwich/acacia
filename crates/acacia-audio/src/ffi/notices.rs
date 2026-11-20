use super::{event, value};
use crate::{AudioEvents, AudioInputPermission, AudioNotice, BeatClock};
use acacia_scripting_core::FfiAudioNotice;
use acacia_scripting_core::abi;
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};

/// Subdivision notices (kind 5) carry quantization kind in `instance` and
/// its multiple in `position`; `index` is the grid-line ordinal within the bar.
/// Session notices (kind 11) carry state in `index`, reason in `bar`, and
/// recovery result in `instance`, using the corresponding audio session enums.
/// Device-list notices (kind 6) carry a change index in `index`. Read its
/// immutable lists with `acacia_audio_device_change_*` before the next poll.
///
/// # Safety
/// `out` must point to `capacity` writable notices. A zero capacity drains nothing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_poll_notices(out: *mut FfiAudioNotice, capacity: i32) -> i32 {
    // SAFETY: the caller passes `out` writable for `capacity` notices, as
    // this export's contract states.
    let out = match unsafe { abi::out_slice(out, capacity) } {
        Ok(out) => out,
        Err(err) => {
            report("out", err);
            return -1;
        }
    };
    if out.is_empty() {
        return 0;
    }
    // Both independent queues can hold a full batch. A concurrent producer
    // may refill them while polling, so bound retained payloads per call too.
    let limit = out
        .len()
        .min(crate::event::concurrency::MAX_POLLED_DECISIONS);
    let out = &mut out[..limit];
    let concurrency = super::concurrency_notices::begin_poll();
    let sample_rate = read_resource_optional::<BeatClock, _>(BeatClock::sample_rate)
        .flatten()
        .unwrap_or(0);
    let count = write_resource_optional::<AudioEvents, _>(|events| {
        events.begin_device_change_poll();
        let mut count = 0;
        while count < out.len() {
            let Some(stored) = events.poll_managed_entry() else {
                break;
            };
            let mut value = FfiAudioNotice {
                kind: 0,
                input_session: 0,
                instance: 0,
                index: 0,
                bar: 0,
                beat: 0.0,
                dsp_sample: 0,
                sample_rate,
                position: 0.0,
            };
            match stored.notice {
                AudioNotice::ConcurrencyDecision(decision) => {
                    value.kind = 12;
                    value.dsp_sample = decision.dsp_sample;
                    value.sample_rate = decision.sample_rate;
                    let Some(shared) = concurrency.as_ref() else {
                        continue;
                    };
                    value.index =
                        super::concurrency_notices::retain(shared, decision, stored._storage);
                }
                AudioNotice::Marker {
                    event,
                    marker,
                    dsp_sample,
                } => {
                    let Some(marker_definition) = events.marker(event, marker) else {
                        continue;
                    };
                    value.kind = 0;
                    value.instance = event.0;
                    value.index = marker;
                    value.dsp_sample = dsp_sample;
                    value.position = marker_definition.position_seconds;
                }
                AudioNotice::Beat {
                    beat,
                    bar,
                    beat_in_bar,
                    dsp_sample,
                } => {
                    value.kind = 1;
                    value.beat = beat;
                    value.bar = bar;
                    value.index = u32::from(beat_in_bar);
                    value.dsp_sample = dsp_sample;
                }
                AudioNotice::Bar { bar, dsp_sample } => {
                    value.kind = 2;
                    value.bar = bar;
                    value.dsp_sample = dsp_sample;
                }
                AudioNotice::ProgrammerRequest { event, dsp_sample } => {
                    if events
                        .instance(event)
                        .is_none_or(|instance| instance.is_released())
                    {
                        continue;
                    }
                    value.kind = 3;
                    value.instance = event.0;
                    value.dsp_sample = dsp_sample;
                }
                AudioNotice::EventStopped { event } => {
                    value.kind = 4;
                    value.instance = event.0;
                    value.index = u32::from(
                        events
                            .instance(event)
                            .is_none_or(|instance| instance.is_released()),
                    );
                }
                AudioNotice::Subdivision {
                    quantization,
                    index,
                    bar,
                    beat,
                    dsp_sample,
                } => {
                    value.kind = 5;
                    let grid = super::clock::ffi_quantization(quantization);
                    value.instance = u32::from(grid.kind);
                    value.position = f32::from(grid.multiple);
                    value.index = index;
                    value.bar = bar;
                    value.beat = beat;
                    value.dsp_sample = dsp_sample;
                }
                AudioNotice::DeviceListChanged(change) => {
                    value.kind = 6;
                    value.index = events.retain_polled_device_change(change);
                }
                AudioNotice::InputDeviceLost { session } => {
                    value.kind = 7;
                    value.input_session = session.0;
                }
                AudioNotice::InputPermission(state) => {
                    value.kind = 8;
                    value.index = u32::from(permission_code(state));
                }
                AudioNotice::OutputDeviceChanged => value.kind = 9,
                AudioNotice::OutputDeviceFailed => value.kind = 10,
                AudioNotice::SessionStateChanged(change) => {
                    value.kind = 11;
                    value.index = change.state as u32;
                    value.bar = change.reason as u32;
                    value.instance = change.recovery as u32;
                }
            }
            out[count].write(value);
            count += 1;
        }
        count
    })
    .flatten()
    .unwrap_or(0);
    super::concurrency_notices::append(out, count) as i32
}

/// The managed code of a permission state, `AudioInputPermission` in C#.
pub(super) fn permission_code(state: AudioInputPermission) -> u8 {
    match state {
        AudioInputPermission::Undetermined => 0,
        AudioInputPermission::Pending => 1,
        AudioInputPermission::Granted => 2,
        AudioInputPermission::Denied => 3,
    }
}

/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_marker_name(
    id: u32,
    marker: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    event::read(|events| {
        let marker = events
            .marker(crate::AudioEventId(id), marker)
            .ok_or_else(|| crate::AudioError::InvalidEvent("unknown marker".into()))?;
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        Ok(value::copy_text(&marker.name, out))
    })
    .unwrap_or(-1)
}
