//! Driving parsed AV1 pictures through one Vulkan Video session.

use std::collections::VecDeque;
use std::sync::Arc;

use acacia_rhi_ash::VulkanInterop;
use acacia_video::decode::{
    DecodeInterrupt, Demuxer, DisplayGeometry, FrameColor, FramePayload, FrameTimeline, InterruptFlag, OpenedAv1Track,
    VideoAudioMetadata, VideoDecoder, VideoError, VideoFrame, Yuv420Planes, cicp_frame_color,
};
use acacia_video::{VideoCodec, VideoContainer, VideoSource};
use ash::vk;

use crate::av1::{ParseError, ParsedFrame, Parser, Picture, SequenceHeader, ShowExisting, StdPictureInfo};
use crate::probe::ProbeSupport;
use crate::session::{DecodeSubmission, DecodedPlanes, Session, SessionError};

pub(crate) struct VulkanDecoder {
    interop: VulkanInterop,
    support: ProbeSupport,
    demuxer: Demuxer,
    parser: Parser,
    session: Option<Session>,
    active_sequence: Option<SequenceHeader>,
    pending: VecDeque<VideoFrame>,
    finished: bool,
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
    timeline: FrameTimeline,
    discard_before: Option<f64>,
    audio_metadata: Option<VideoAudioMetadata>,
    // Rotation and pixel aspect the container states for the track.
    geometry: DisplayGeometry,
    interrupt: Arc<InterruptFlag>,
}

impl VulkanDecoder {
    pub(crate) fn open(
        interop: VulkanInterop,
        support: ProbeSupport,
        source: Arc<dyn VideoSource>,
    ) -> Result<Self, VideoError> {
        let opened = OpenedAv1Track::open(source, "Vulkan Video")?;

        let mut parser = Parser::new();
        for configuration in &opened.track.codec_configurations {
            parser.parse_configuration(configuration).map_err(parser_error)?;
        }
        let active_sequence = parser.sequence().cloned();
        let session = active_sequence
            .as_ref()
            .map(|sequence| create_session(&interop, &support, sequence))
            .transpose()?;
        let width = nonzero_or(
            opened.track.width,
            active_sequence.as_ref().map_or(0, |sequence| sequence.max_frame_width),
        );
        let height = nonzero_or(
            opened.track.height,
            active_sequence.as_ref().map_or(0, |sequence| sequence.max_frame_height),
        );

        Ok(Self {
            interop,
            support,
            demuxer: opened.demuxer,
            parser,
            session,
            active_sequence,
            pending: VecDeque::new(),
            finished: false,
            width,
            height,
            frame_rate: opened.frame_rate,
            duration: opened.duration,
            timeline: opened.timeline,
            discard_before: None,
            audio_metadata: opened.audio_metadata,
            geometry: opened.track.geometry,
            interrupt: opened.interrupt,
        })
    }

    fn attribute<T>(&self, result: Result<T, VideoError>) -> Result<T, VideoError> {
        match result {
            Err(_) if self.interrupt.is_set() => Err(VideoError::Interrupted),
            other => other,
        }
    }

    fn activate_sequence(&mut self, sequence: &SequenceHeader) -> Result<(), VideoError> {
        if self.active_sequence.as_ref() == Some(sequence) && self.session.is_some() {
            return Ok(());
        }
        let replacement = create_session(&self.interop, &self.support, sequence)?;
        self.session = Some(replacement);
        self.active_sequence = Some(sequence.clone());
        self.width = nonzero_or(self.width, sequence.max_frame_width);
        self.height = nonzero_or(self.height, sequence.max_frame_height);
        Ok(())
    }

    fn process_packet(&mut self, packet: acacia_video::Packet) -> Result<(), VideoError> {
        let parsed = self.parser.parse_packet(&packet.data).map_err(parser_error)?;
        if let Some(sequence) = parsed.sequence_headers.last() {
            self.activate_sequence(sequence)?;
        }
        for frame in parsed.frames {
            if self.interrupt.is_set() {
                return Err(VideoError::Interrupted);
            }
            match frame {
                ParsedFrame::Coded(picture) => {
                    self.decode_picture(&packet.data, *picture, packet.pts, packet.duration)?;
                }
                ParsedFrame::ShowExisting(existing) => {
                    self.show_existing(existing, packet.pts, packet.duration)?;
                }
            }
        }
        Ok(())
    }

    fn decode_picture(
        &mut self,
        packet: &[u8],
        picture: Picture,
        pts: Option<f64>,
        duration: Option<f64>,
    ) -> Result<(), VideoError> {
        if picture.film_grain.apply_grain {
            return Err(VideoError::Unsupported(
                "AV1 film-grain synthesis is not supported by the Vulkan output profile".to_owned(),
            ));
        }
        let extent = vk::Extent2D {
            width: picture.size.upscaled_width,
            height: picture.size.frame_height,
        };
        let std_picture = picture.std_picture_info();
        let planes = {
            let session = self
                .session
                .as_mut()
                .ok_or_else(|| VideoError::Decode("AV1 picture appeared before a Vulkan sequence session".into()))?;
            session
                .decode(
                    decode_submission(packet, &picture, &std_picture, extent),
                    &self.interrupt,
                )
                .map_err(session_error)?
        };
        if picture.show_frame {
            self.queue_frame(planes, extent, pts, duration)?;
        }
        Ok(())
    }

    fn show_existing(
        &mut self,
        existing: ShowExisting,
        pts: Option<f64>,
        duration: Option<f64>,
    ) -> Result<(), VideoError> {
        let (planes, extent) = self
            .session
            .as_mut()
            .ok_or_else(|| VideoError::Decode("AV1 show_existing_frame has no Vulkan session".to_owned()))?
            .read_existing(existing.slot, existing.refresh_frame_flags)
            .map_err(session_error)?;
        self.queue_frame(planes, extent, pts, duration)
    }

    fn queue_frame(
        &mut self,
        planes: DecodedPlanes,
        extent: vk::Extent2D,
        pts: Option<f64>,
        duration: Option<f64>,
    ) -> Result<(), VideoError> {
        let sequence = self
            .active_sequence
            .as_ref()
            .ok_or_else(|| VideoError::Decode("decoded AV1 frame has no active sequence header".to_owned()))?;
        let placed = self.timeline.place(pts, duration);
        let y_stride = usize::try_from(extent.width)
            .map_err(|_| VideoError::Decode("AV1 luma stride exceeds usize".to_owned()))?;
        let uv_stride = usize::try_from(extent.width.div_ceil(2))
            .map_err(|_| VideoError::Decode("AV1 chroma stride exceeds usize".to_owned()))?;
        let mut frame = VideoFrame::new(
            FramePayload::Yuv420Planar(Yuv420Planes {
                y: planes.y,
                u: planes.u,
                v: planes.v,
                y_stride,
                uv_stride,
            }),
            extent.width,
            extent.height,
        );
        frame.color = frame_color(sequence, extent)?;
        frame.geometry = self.geometry;
        frame.pts = placed.pts;
        frame.duration = placed.duration;
        self.pending.push_back(frame);
        Ok(())
    }

    fn pull_next(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        loop {
            if self.interrupt.is_set() {
                return Err(VideoError::Interrupted);
            }
            while let Some(frame) = self.pending.pop_front() {
                if self
                    .discard_before
                    .is_some_and(|target| frame.pts + frame.duration <= target)
                {
                    continue;
                }
                self.discard_before = None;
                return Ok(Some(frame));
            }
            if self.finished {
                return Ok(None);
            }
            let Some(packet) = self.demuxer.next_video_packet()? else {
                self.finished = true;
                return Ok(None);
            };
            self.process_packet(packet)?;
        }
    }

    fn reposition(&mut self, time: f64) -> Result<(), VideoError> {
        if !time.is_finite() {
            return Err(VideoError::Decode(format!("seek to {time}s: out of range")));
        }
        let time = time.max(0.0);
        self.demuxer.seek(self.timeline.container_time(time))?;
        if let Some(session) = &mut self.session {
            session.reset().map_err(session_error)?;
        }
        self.parser.reset();
        self.pending.clear();
        self.finished = false;
        self.timeline.reset_to(time);
        self.discard_before = Some(time);
        Ok(())
    }
}

impl VideoDecoder for VulkanDecoder {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        let result = self.pull_next();
        self.attribute(result)
    }

    fn seek(&mut self, time: f64) -> Result<(), VideoError> {
        let result = self.reposition(time);
        self.attribute(result)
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

    fn audio_metadata(&self) -> Option<VideoAudioMetadata> {
        self.audio_metadata.clone()
    }

    fn codec(&self) -> VideoCodec {
        VideoCodec::Av1
    }

    fn container(&self) -> VideoContainer {
        self.demuxer.container().clone()
    }

    fn interrupt_handle(&self) -> Option<Arc<dyn DecodeInterrupt + Send + Sync>> {
        Some(Arc::clone(&self.interrupt) as Arc<dyn DecodeInterrupt + Send + Sync>)
    }
}

fn create_session(
    interop: &VulkanInterop,
    support: &ProbeSupport,
    sequence: &SequenceHeader,
) -> Result<Session, VideoError> {
    let standard = sequence.std_header().map_err(parser_error)?;
    Session::new(
        interop.clone(),
        support.clone(),
        standard.header(),
        vk::Extent2D {
            width: sequence.max_frame_width,
            height: sequence.max_frame_height,
        },
        u32::from(sequence.operating_point_level()),
    )
    .map_err(session_error)
}

fn decode_submission<'a>(
    packet: &'a [u8],
    picture: &Picture,
    standard: &'a StdPictureInfo,
    extent: vk::Extent2D,
) -> DecodeSubmission<'a> {
    DecodeSubmission {
        packet,
        picture_info: standard.picture_info(),
        reference_info: *standard.reference_info(),
        frame_header_offset: picture.frame_header_offset,
        tile_offsets: standard.tile_offsets(),
        tile_sizes: standard.tile_sizes(),
        reference_frame_indices: picture.reference_frame_indices,
        coded_extent: extent,
        showable: picture.showable_frame,
    }
}

fn frame_color(sequence: &SequenceHeader, extent: vk::Extent2D) -> Result<FrameColor, VideoError> {
    let config = &sequence.color_config;
    cicp_frame_color(
        u32::from(config.matrix_coefficients),
        config.color_range,
        u32::from(config.color_primaries),
        u32::from(config.transfer_characteristics),
        extent.width,
        extent.height,
    )
}

fn parser_error(error: ParseError) -> VideoError {
    match error {
        ParseError::UnsupportedSequence(detail) => VideoError::Unsupported(detail),
        other => VideoError::Decode(other.to_string()),
    }
}

fn session_error(error: SessionError) -> VideoError {
    match error {
        SessionError::Interrupted => VideoError::Interrupted,
        SessionError::Unsupported(detail) => VideoError::Unsupported(detail),
        other => VideoError::Decode(other.to_string()),
    }
}

fn nonzero_or(value: u32, fallback: u32) -> u32 {
    if value == 0 { fallback } else { value }
}
