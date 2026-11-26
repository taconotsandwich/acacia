use super::*;
use acacia_audio_voice::voice::monitor::RenderProgress;
use acacia_audio_voice::voice::time_stretch::mapping::{SourceFrame, StreamFrame};

#[derive(Default)]
pub(super) struct Publication {
    pending: Option<Span>,
}

struct Span {
    source: SourceFrame,
    start: f64,
    end: f64,
    step: f64,
    frames: usize,
    sample: u64,
    stream_start: f64,
    stream_end: f64,
}

fn same_stream(a: Option<StreamFrame>, b: Option<StreamFrame>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.route == b.route && a.generation == b.generation,
        (None, None) => true,
        _ => false,
    }
}

fn same_mode(a: SourceFrame, b: SourceFrame) -> bool {
    a.looping == b.looping
        && a.loop_start == b.loop_start
        && a.loop_end == b.loop_end
        && same_stream(a.stream, b.stream)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 128.0 * f64::EPSILON * a.abs().max(b.abs()).max(1.0)
}

impl Publication {
    pub(super) fn record(
        &mut self,
        voice: &mut ActiveVoice,
        processor: &PreparedTimeStretch,
        start: f64,
        end: f64,
        sample: u64,
    ) {
        let mut cursor = resample::snap_source_frame(start);
        let end = resample::snap_source_frame(end);
        while cursor < end {
            let index = cursor.floor() as u64;
            let source = processor.mapping.get(index);
            let fraction = cursor.fract();
            let mut until = ((index + 1) as f64).min(end);
            let mut last = source;
            let mut advanced = (until - cursor) * source.advanced;
            while until < end {
                let next = processor.mapping.get(until as u64);
                let contiguous_stream = match (last.stream, next.stream) {
                    (Some(a), Some(b)) => a.consumed + last.advanced as u64 == b.consumed,
                    (None, None) => true,
                    _ => false,
                };
                if !same_mode(source, next) || !close(last.end, next.start) || !contiguous_stream {
                    break;
                }
                let next_until = (until + 1.0).min(end);
                advanced += (next_until - until) * next.advanced;
                until = next_until;
                last = next;
            }
            let last_fraction = if until.fract() == 0.0 {
                1.0
            } else {
                until.fract()
            };
            let stream_start = source.stream.map_or(0.0, |stream| {
                stream.consumed as f64 + fraction * source.advanced
            });
            let span = Span {
                source,
                start: source.at(fraction),
                end: last.at(last_fraction),
                step: advanced,
                frames: 1,
                sample,
                stream_start,
                stream_end: stream_start + advanced,
            };
            self.append(voice, span);
            cursor = until;
        }
    }

    fn append(&mut self, voice: &mut ActiveVoice, span: Span) {
        if let Some(previous) = &mut self.pending
            && previous.sample + previous.frames as u64 == span.sample
            && same_mode(previous.source, span.source)
            && close(previous.end, span.start)
            && close(previous.step, span.step)
            && (span.source.stream.is_none() || close(previous.stream_end, span.stream_start))
        {
            previous.frames += 1;
            previous.end = span.end;
            previous.stream_end = span.stream_end;
            return;
        }
        self.flush(voice);
        self.pending = Some(span);
    }

    pub(super) fn flush(&mut self, voice: &mut ActiveVoice) {
        let Some(span) = self.pending.take() else {
            return;
        };
        if let Some(monitor) = voice.monitor.as_ref().filter(|_| !voice.transition_out) {
            let rate = f64::from(voice.clip_sample_rate);
            monitor.record_progress(
                RenderProgress {
                    start: span.start / rate,
                    end: span.end / rate,
                    step: span.step / rate,
                    frames: span.frames,
                    dsp_sample: span.sample,
                    loop_region: (span.source.loop_end > span.source.loop_start)
                        .then_some(span.source.loop_start / rate..span.source.loop_end / rate),
                    looping: span.source.looping,
                },
                voice.marker_writer.as_mut(),
            );
        }
        if let Some(stream) = span.source.stream
            && let Some(route) = &voice.time_stretch_routes[usize::from(stream.route)]
        {
            route.stage(
                span.sample,
                span.frames,
                stream.generation,
                span.stream_start,
                span.stream_end,
            );
        }
    }
}
