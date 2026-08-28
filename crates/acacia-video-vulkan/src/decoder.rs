//! Driving parsed AV1 pictures through one Vulkan Video session.

use std::collections::VecDeque;
use std::sync::Arc;

use acacia_gpu::VulkanInterop;
use acacia_video::decode::{
    decode_opus_track, ColorMatrix, ColorPrimaries, ColorRange, DecodeInterrupt, Demuxer,
    DisplayGeometry, FrameColor, FramePayload, FrameTimeline, InterruptFlag, TransferFunction,
    VideoAudioMetadata, VideoAudioTrack, VideoDecoder, VideoError, VideoFrame, Yuv420Planes,
};
use acacia_video::{VideoCodec, VideoContainer, VideoSource};
use ash::vk;

use crate::av1::{
    ParseError, ParsedFrame, Parser, Picture, SequenceHeader, ShowExisting, StdPictureInfo,
};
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
    audio: Option<VideoAudioTrack>,
    audio_metadata: Option<VideoAudioMetadata>,
    interrupt: Arc<InterruptFlag>,
}

impl VulkanDecoder {
    pub(crate) fn open(
        interop: VulkanInterop,
        support: ProbeSupport,
        source: Arc<dyn VideoSource>,
        decode_audio: bool,
    ) -> Result<Self, VideoError> {
        let interrupt = Arc::new(InterruptFlag::default());
        let mut demuxer = Demuxer::open(Arc::clone(&source), Arc::clone(&interrupt))?;
        let track = demuxer.video().clone();
        if !matches!(track.codec, VideoCodec::Av1 | VideoCodec::Other(_)) {
            return Err(VideoError::Unsupported(format!(
                "Vulkan Video decodes AV1, not {}",
                track.codec
            )));
        }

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

        let mut parser = Parser::new();
        for configuration in &track.codec_configurations {
            parser
                .parse_configuration(configuration)
                .map_err(parser_error)?;
        }
        let active_sequence = parser.sequence().cloned();
        let session = active_sequence
            .as_ref()
            .map(|sequence| create_session(&interop, &support, sequence))
            .transpose()?;
        let width = nonzero_or(
            track.width,
            active_sequence
                .as_ref()
                .map_or(0, |sequence| sequence.max_frame_width),
        );
        let height = nonzero_or(
            track.height,
            active_sequence
                .as_ref()
                .map_or(0, |sequence| sequence.max_frame_height),
        );

        let audio_metadata = demuxer.audio().map(|track| track.metadata.clone());
        let audio = if decode_audio {
            decode_opus_track(Demuxer::open(source, Arc::clone(&interrupt))?, duration)?
        } else {
            None
        };

        Ok(Self {
            interop,
            support,
            demuxer,
            parser,
            session,
            active_sequence,
            pending: VecDeque::new(),
            finished: false,
            width,
            height,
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
        let parsed = self
            .parser
            .parse_packet(&packet.data)
            .map_err(parser_error)?;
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
            let session = self.session.as_mut().ok_or_else(|| {
                VideoError::Decode("AV1 picture appeared before a Vulkan sequence session".into())
            })?;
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
            .ok_or_else(|| {
                VideoError::Decode("AV1 show_existing_frame has no Vulkan session".to_owned())
            })?
            .read_existing(existing.slot, existing.refresh_frame_flags, &self.interrupt)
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
        let sequence = self.active_sequence.as_ref().ok_or_else(|| {
            VideoError::Decode("decoded AV1 frame has no active sequence header".to_owned())
        })?;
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
        frame.geometry = DisplayGeometry::default();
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
    }
}

fn frame_color(sequence: &SequenceHeader, extent: vk::Extent2D) -> Result<FrameColor, VideoError> {
    let config = &sequence.color_config;
    Ok(FrameColor {
        matrix: match config.matrix_coefficients {
            4..=7 => ColorMatrix::Bt601,
            2 if extent.width < 1280 && extent.height <= 576 => ColorMatrix::Bt601,
            _ => ColorMatrix::Bt709,
        },
        range: if config.color_range {
            ColorRange::Full
        } else {
            ColorRange::Limited
        },
        primaries: match config.color_primaries {
            4..=7 | 22 => ColorPrimaries::Bt601,
            9 => ColorPrimaries::Bt2020,
            _ => ColorPrimaries::Bt709,
        },
        transfer: match config.transfer_characteristics {
            16 => return Err(hdr_error("SMPTE ST 2084 (PQ)")),
            18 => return Err(hdr_error("ARIB STD-B67 (HLG)")),
            4 => TransferFunction::Gamma22,
            5 => TransferFunction::Gamma28,
            8 => TransferFunction::Linear,
            _ => TransferFunction::Srgb,
        },
    })
}

fn hdr_error(name: &str) -> VideoError {
    VideoError::Unsupported(format!(
        "high dynamic range video is not supported: this source signals the {name} transfer function, which carries absolute luminance an SDR surface cannot show"
    ))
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
    if value == 0 {
        fallback
    } else {
        value
    }
}
