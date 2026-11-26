use super::*;
use acacia_audio_voice::voice::time_stretch::mapping::{SourceFrame, StreamFrame};
use acacia_audio_voice::voice::time_stretch::processor::InputFrame;

pub(super) fn frame(
    voice: &mut ActiveVoice,
    cursor: &mut u64,
    invalidated: &mut bool,
    samples: &mut [f32],
) -> InputFrame {
    let channels = usize::from(voice.clip_channels);
    debug_assert_eq!(samples.len(), channels);
    match &mut voice.sample_source {
        VoiceSampleSource::Buffer(data) => {
            let total = (data.len() / channels) as u64;
            let bounds = voice.loop_region.clone().unwrap_or(0..total);
            if voice.looping && *cursor >= bounds.end {
                *cursor = bounds.start + (*cursor - bounds.start) % (bounds.end - bounds.start);
            }
            if *cursor >= total {
                return InputFrame::End;
            }
            samples[..channels].copy_from_slice(&data[*cursor as usize * channels..][..channels]);
            let position = advance(cursor, voice.looping, Some(bounds), None);
            InputFrame::Frame { position }
        }
        VoiceSampleSource::Stream(stream) => {
            if !voice.looping
                && voice
                    .loop_region
                    .as_ref()
                    .is_some_and(|region| *cursor >= region.end)
            {
                let Some(release) = &mut voice.release_source else {
                    return InputFrame::End;
                };
                std::mem::swap(stream, release);
                voice.loop_region = None;
            }
            match stream.synchronize_resample_generation() {
                Some(false) => {}
                Some(true) => {
                    *invalidated = true;
                    return InputFrame::Pending;
                }
                None => return InputFrame::Pending,
            }
            let route = if let Some(index) = voice
                .time_stretch_routes
                .iter()
                .position(|route| route.as_ref().is_some_and(|route| route.matches(stream)))
            {
                index
            } else {
                let index = voice
                    .time_stretch_routes
                    .iter()
                    .position(Option::is_none)
                    .expect("body and release routes");
                voice.time_stretch_routes[index] = Some(stream.playback_route());
                index
            };
            let result = stream.pull_resample_input(1);
            if result.status == StreamingReadStatus::Flushed || result.generation_changed {
                *invalidated = true;
                return InputFrame::Pending;
            }
            if stream.resample_input().len() < channels {
                return if result.status == StreamingReadStatus::Ended {
                    InputFrame::End
                } else {
                    InputFrame::Pending
                };
            }
            samples[..channels].copy_from_slice(&stream.resample_input()[..channels]);
            let consumed = stream.processing_cursor();
            stream.discard_resample_input(1);
            let position = advance(
                cursor,
                voice.looping,
                voice.loop_region.clone(),
                Some(StreamFrame {
                    route: route as u8,
                    generation: consumed.generation,
                    consumed: consumed.consumed_frames,
                }),
            );
            InputFrame::Frame { position }
        }
        _ => unreachable!("validated time stretch source"),
    }
}

fn advance(
    cursor: &mut u64,
    looping: bool,
    bounds: Option<std::ops::Range<u64>>,
    stream: Option<StreamFrame>,
) -> SourceFrame {
    let start = *cursor;
    *cursor = cursor.saturating_add(1);
    let (loop_start, loop_end) = bounds.map_or((0, 0), |region| (region.start, region.end));
    if looping && loop_end > loop_start && *cursor >= loop_end {
        *cursor = loop_start + (*cursor - loop_start) % (loop_end - loop_start);
    }
    SourceFrame {
        start: start as f64,
        end: *cursor as f64,
        advanced: 1.0,
        looping,
        loop_start: loop_start as f64,
        loop_end: loop_end as f64,
        stream,
    }
}
