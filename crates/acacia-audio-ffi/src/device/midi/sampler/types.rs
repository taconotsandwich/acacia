use super::*;
use acacia_audio_core::engine::Validate;
use acacia_audio_midi::{MidiQueueOptions, sampler::MidiSamplerOptions, sampler::MidiSamplerStatus};

/// The sampler configuration a script passed, refused when a flag is out of
/// range or a limit fails validation.
pub(super) fn resolve_sampler_options(value: FfiMidiSamplerOptions) -> Result<MidiSamplerOptions, StatusCode> {
    if value.looping > 1 || value.reserved != 0 {
        return Err(value::invalid("MIDI looping must be 0 or 1 and reserved must be zero"));
    }
    let options = MidiSamplerOptions::default()
        .with_max_voices(value.max_voices)
        .with_drum_channels(value.drum_channels)
        .with_device_id(value.device_id)
        .with_looping(value.looping != 0)
        .with_queue(
            MidiQueueOptions::default()
                .with_capacity(value.queue_capacity)
                .with_max_bytes(value.queue_max_bytes),
        )
        .with_max_message_bytes(value.max_message_bytes);
    options.validate().map_err(status_from_audio_error)?;
    Ok(options)
}

pub(super) fn sampler_options_info(value: MidiSamplerOptions) -> FfiMidiSamplerOptions {
    FfiMidiSamplerOptions {
        max_voices: value.max_voices,
        drum_channels: value.drum_channels,
        device_id: value.device_id,
        looping: u8::from(value.looping),
        reserved: 0,
        queue_capacity: value.queue.capacity,
        queue_max_bytes: value.queue.max_bytes,
        max_message_bytes: value.max_message_bytes,
    }
}

pub(super) fn sampler_status_info(value: MidiSamplerStatus) -> FfiMidiSamplerStatus {
    FfiMidiSamplerStatus {
        position_frames: value.position_frames,
        loop_count: value.loop_count,
        active_notes: value.active_notes,
        pending_messages: value.pending_messages,
        messages: value.messages,
        unsupported_messages: value.unsupported_messages,
        malformed_messages: value.malformed_messages,
        oversized_messages: value.oversized_messages,
        stolen_notes: value.stolen_notes,
        dropped_notes: value.dropped_notes,
        unmapped_notes: value.unmapped_notes,
        rejected_messages: value.rejected_messages,
        late_messages: value.late_messages,
    }
}
