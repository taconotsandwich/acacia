use std::cmp::Ordering;
use std::sync::Arc;

use acacia_video::{
    decode_opus_track, ColorRange, DecodeInterrupt, Demuxer, FramePayload, FrameTimeline,
    InterruptFlag, VideoAudioMetadata, VideoAudioTrack, VideoCodec, VideoContainer, VideoDecoder,
    VideoError, VideoFrame, VideoSource, Yuv420Planes,
};

use crate::ffi::{RawFrame, Session};

/// AV1 signals initial display delay in four bits. Holding sixteen decoded
/// pictures covers every representable delay, including the ten-picture buffer
/// used when the signal is absent; once a seventeenth arrives, the smallest PTS
/// cannot still be preceded by a picture held inside the hardware decoder.
const REORDER_DEPTH: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Feeding {
    Packets,
    Draining,
    Finished,
}

struct QueuedFrame {
    frame: RawFrame,
    arrival: u64,
}

pub(crate) struct VideoToolboxDecoder {
    demuxer: Demuxer,
    session: Session,
    feeding: Feeding,
    reorder: Vec<QueuedFrame>,
    next_arrival: u64,
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
    timeline: FrameTimeline,
    discard_before: Option<f64>,
    audio: Option<VideoAudioTrack>,
    audio_metadata: Option<VideoAudioMetadata>,
    interrupt: Arc<InterruptFlag>,
}

impl VideoToolboxDecoder {
    pub(crate) fn open(
        source: Arc<dyn VideoSource>,
        decode_audio: bool,
    ) -> Result<Self, VideoError> {
        let interrupt = Arc::new(InterruptFlag::default());
        let mut demuxer = Demuxer::open(Arc::clone(&source), Arc::clone(&interrupt))?;
        let track = demuxer.video().clone();
        if !matches!(track.codec, VideoCodec::Av1 | VideoCodec::Other(_)) {
            return Err(VideoError::Unsupported(format!(
                "VideoToolbox backend decodes AV1, not {}",
                track.codec
            )));
        }
        if track.width == 0 || track.height == 0 {
            return Err(VideoError::Unsupported(
                "AV1 video track states no coded dimensions for VideoToolbox".into(),
            ));
        }
        let configuration = track
            .codec_configurations
            .iter()
            .find(|configuration| configuration.first() == Some(&0x81))
            .ok_or_else(|| {
                VideoError::Unsupported(
                    "AV1 video track states no AV1CodecConfigurationRecord beginning with marker/version byte 0x81; VideoToolbox cannot build a hardware session without av1C or CodecPrivate".into(),
                )
            })?
            .clone();

        let first = demuxer.peek_video_packet()?;
        let frame_duration = first
            .and_then(|packet| packet.duration)
            .filter(|duration| duration.is_finite() && *duration > 0.0);
        let origin = first.and_then(|packet| packet.pts).unwrap_or(0.0);
        let frame_rate = frame_duration.map_or(FrameTimeline::FALLBACK_FRAME_RATE, |duration| {
            (1.0 / duration) as f32
        });
        let timeline = FrameTimeline::new(frame_rate, origin);
        let duration = timeline.track_duration(demuxer.duration().unwrap_or(0.0));

        let audio_metadata = demuxer.audio().map(|track| track.metadata.clone());
        let audio = if decode_audio {
            decode_opus_track(Demuxer::open(source, Arc::clone(&interrupt))?, duration)?
        } else {
            None
        };
        let session = Session::new(track.width, track.height, &configuration)?;

        Ok(Self {
            demuxer,
            session,
            feeding: Feeding::Packets,
            reorder: Vec::new(),
            next_arrival: 0,
            width: track.width,
            height: track.height,
            frame_rate,
            duration,
            timeline,
            discard_before: None,
            audio,
            audio_metadata,
            interrupt,
        })
    }

    fn attribute<T>(&self, result: Result<T, VideoError>) -> Result<T, VideoError> {
        match result {
            Err(_) if self.interrupt.is_set() => Err(VideoError::Interrupted),
            other => other,
        }
    }

    fn pull_next(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        loop {
            if self.interrupt.is_set() {
                return Err(VideoError::Interrupted);
            }
            if let Some(raw) = self.pull_raw_frame()? {
                let frame = self.place(raw);
                if let Some(target) = self.discard_before {
                    if frame.pts + frame.duration <= target {
                        continue;
                    }
                    self.discard_before = None;
                }
                return Ok(Some(frame));
            }
            if self.feeding == Feeding::Finished {
                return Ok(None);
            }
        }
    }

    fn pull_raw_frame(&mut self) -> Result<Option<RawFrame>, VideoError> {
        loop {
            if self.interrupt.is_set() {
                return Err(VideoError::Interrupted);
            }
            if reorder_can_emit(self.feeding, self.reorder.len()) {
                if let Some(frame) = self.pop_earliest() {
                    return Ok(Some(frame));
                }
                if self.feeding == Feeding::Draining {
                    self.feeding = Feeding::Finished;
                }
                return Ok(None);
            }

            let Some(packet) = self.demuxer.next_video_packet()? else {
                self.feeding = Feeding::Draining;
                let outputs = self.session.finish()?;
                self.queue(outputs)?;
                continue;
            };
            let outputs = self
                .session
                .decode(&packet.data, packet.pts, packet.duration)?;
            self.queue(outputs)?;
        }
    }

    fn queue(&mut self, outputs: Vec<Result<RawFrame, VideoError>>) -> Result<(), VideoError> {
        for output in outputs {
            let frame = output?;
            let arrival = self.next_arrival;
            self.next_arrival = self.next_arrival.checked_add(1).ok_or_else(|| {
                VideoError::Decode("VideoToolbox output sequence exceeded u64".into())
            })?;
            self.reorder.push(QueuedFrame { frame, arrival });
        }
        Ok(())
    }

    fn pop_earliest(&mut self) -> Option<RawFrame> {
        let index = earliest_index(&self.reorder)?;
        Some(self.reorder.swap_remove(index).frame)
    }

    fn place(&mut self, raw: RawFrame) -> VideoFrame {
        let placed = self.timeline.place(raw.pts, raw.duration);
        // FramePayload has no IOSurface-backed variant yet. The zero-copy import
        // into an MTLTexture belongs to the "one colour path, four producers"
        // item that adds that payload; until then, this tight planar copy is the
        // honest boundary between VideoToolbox-owned NV12 and an owned frame.
        let planes = Yuv420Planes {
            y: raw.y,
            u: raw.u,
            v: raw.v,
            y_stride: raw.width as usize,
            uv_stride: raw.width.div_ceil(2) as usize,
        };
        let mut frame = VideoFrame::new(FramePayload::Yuv420Planar(planes), raw.width, raw.height);
        frame.color = raw.color;
        frame.color.range = ColorRange::Limited;
        frame.pts = placed.pts;
        frame.duration = placed.duration;
        frame
    }

    fn reposition(&mut self, time: f64) -> Result<(), VideoError> {
        let time = time.max(0.0);
        self.demuxer.seek(self.timeline.container_time(time))?;
        self.session.flush()?;
        self.reorder.clear();
        self.feeding = Feeding::Packets;
        self.timeline.reset_to(time);
        self.discard_before = Some(time);
        Ok(())
    }
}

impl VideoDecoder for VideoToolboxDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let frame = self.pull_next();
        self.attribute(frame)
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        let moved = self.reposition(time);
        self.attribute(moved)
    }

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn frame_rate(&self) -> f32 {
        self.frame_rate
    }

    fn duration(&self) -> f64 {
        self.duration
    }

    fn frame_count(&self) -> Option<usize> {
        None
    }

    fn audio(&self) -> Option<VideoAudioTrack> {
        self.audio.clone()
    }

    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        self.audio_metadata.clone()
    }

    fn codec(&self) -> VideoCodec {
        VideoCodec::Av1
    }

    fn container(&self) -> VideoContainer {
        self.demuxer.container().clone()
    }

    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt>> {
        Some(Arc::clone(&self.interrupt) as Arc<dyn DecodeInterrupt>)
    }
}

fn queued_order(left: &QueuedFrame, right: &QueuedFrame) -> Ordering {
    match (left.frame.pts, right.frame.pts) {
        (Some(left_pts), Some(right_pts)) => left_pts
            .total_cmp(&right_pts)
            .then_with(|| left.arrival.cmp(&right.arrival)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => left.arrival.cmp(&right.arrival),
    }
}

fn reorder_can_emit(feeding: Feeding, buffered: usize) -> bool {
    feeding != Feeding::Packets || buffered > REORDER_DEPTH
}

fn earliest_index(frames: &[QueuedFrame]) -> Option<usize> {
    frames
        .iter()
        .enumerate()
        .min_by(|(_, left), (_, right)| queued_order(left, right))
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use acacia_video::FrameColor;

    use super::*;

    #[test]
    fn the_seventeenth_output_releases_the_earliest_presentation_time() {
        let mut frames = (0..=REORDER_DEPTH)
            .map(|arrival| QueuedFrame {
                frame: raw_frame((REORDER_DEPTH - arrival) as f64),
                arrival: arrival as u64,
            })
            .collect::<Vec<_>>();

        assert!(!reorder_can_emit(Feeding::Packets, REORDER_DEPTH));
        assert!(reorder_can_emit(Feeding::Packets, frames.len()));
        let earliest = frames.swap_remove(earliest_index(&frames).expect("a buffered frame"));
        assert_eq!(earliest.frame.pts, Some(0.0));
    }

    fn raw_frame(pts: f64) -> RawFrame {
        RawFrame {
            y: Vec::new(),
            u: Vec::new(),
            v: Vec::new(),
            width: 0,
            height: 0,
            color: FrameColor::default(),
            pts: Some(pts),
            duration: Some(1.0),
        }
    }
}
