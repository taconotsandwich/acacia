use super::*;
use acacia_audio_midi::{
    file::MidiFileDivision, file::MidiFileFormat, file::MidiFileTimedEvent, file::MidiFrameRate,
};
use acacia_scripting_core::{
    FfiMidiFileDispatchInfo, FfiMidiFileEventInfo, FfiMidiFileInfo, FfiMidiFilePlaybackStatus,
    FfiMidiFileTimedInfo, FfiMidiFileTimelineInfo,
};

/// The file's ABI info. `division` keeps the original SMF division encoding,
/// including the signed SMPTE byte.
pub(super) fn file_info(file: &MidiFile) -> FfiMidiFileInfo {
    let division = match file.division() {
        MidiFileDivision::TicksPerQuarter(ticks) => ticks,
        MidiFileDivision::TimeCode {
            frame_rate,
            ticks_per_frame,
        } => {
            let rate = match frame_rate {
                MidiFrameRate::Fps24 => -24i8,
                MidiFrameRate::Fps25 => -25,
                MidiFrameRate::DropFrame30 => -29,
                MidiFrameRate::Fps30 => -30,
            };
            u16::from_be_bytes([rate as u8, ticks_per_frame])
        }
    };
    FfiMidiFileInfo {
        division,
        tracks: file.tracks().len() as u16,
        sequences: file.sequence_count(),
        format: match file.format() {
            MidiFileFormat::SingleTrack => 0,
            MidiFileFormat::SimultaneousTracks => 1,
            MidiFileFormat::IndependentSequences => 2,
        },
    }
}

/// The event's ABI info. `kind` is channel 0, SysEx packet 1 or metadata 2;
/// `detail` is whether a SysEx packet transmits F0 first, or the meta-event
/// type.
pub(super) fn event_info(event: &MidiFileEvent) -> FfiMidiFileEventInfo {
    let (kind, detail) = match &event.kind {
        MidiFileEventKind::Channel(_) => (0, 0),
        MidiFileEventKind::SystemExclusive { starts_message, .. } => (1, u8::from(*starts_message)),
        MidiFileEventKind::Meta { kind, .. } => (2, *kind),
    };
    FfiMidiFileEventInfo {
        tick: event.tick,
        byte_count: payload(event).len() as u32,
        kind,
        detail,
    }
}

pub(super) fn timeline_info(timeline: &MidiFileTimeline) -> FfiMidiFileTimelineInfo {
    FfiMidiFileTimelineInfo {
        duration_frames: timeline.duration_frames(),
        sample_rate: timeline.sample_rate(),
        event_count: timeline.event_count() as u32,
        sequence: timeline.sequence(),
    }
}

pub(super) fn timed_info(event: MidiFileTimedEvent<'_>) -> FfiMidiFileTimedInfo {
    FfiMidiFileTimedInfo {
        sample: event.sample,
        event: event_info(event.event),
        track: event.track,
    }
}

pub(super) fn dispatch_info(
    dispatch: &acacia_audio_midi_io::MidiFileDispatch<'_>,
) -> FfiMidiFileDispatchInfo {
    FfiMidiFileDispatchInfo {
        scheduled_sample: dispatch.scheduled_sample,
        actual_sample: dispatch.actual_sample,
        iteration: dispatch.iteration,
        timed: timed_info(dispatch.event),
    }
}

/// The playback status's ABI form. `flags` bits: runtime active, paused,
/// looping, finished, stopped.
pub(super) fn playback_status(
    status: acacia_audio_midi_io::MidiFilePlaybackStatus,
) -> FfiMidiFilePlaybackStatus {
    FfiMidiFilePlaybackStatus {
        position_frame: status.position_frame,
        iteration: status.iteration,
        dispatched: status.dispatched,
        late: status.late,
        flags: u8::from(status.active)
            | (u8::from(status.paused) << 1)
            | (u8::from(status.looping) << 2)
            | (u8::from(status.finished) << 3)
            | (u8::from(status.stopped) << 4),
    }
}
