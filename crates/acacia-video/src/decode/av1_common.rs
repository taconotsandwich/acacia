use std::sync::Arc;

use super::{
    ColorMatrix, ColorPrimaries, ColorRange, Demuxer, FrameColor, FrameTimeline, InterruptFlag, TransferFunction,
    VideoAudioMetadata, VideoError, VideoTrack,
};
use crate::format::VideoCodec;
use crate::source::VideoSource;

/// Packet/drain phase shared by AV1 decode loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Av1Feeding {
    Packets,
    Draining,
    Finished,
}

/// Container and timing state opened for an AV1 track before backend-specific session creation.
pub struct OpenedAv1Track {
    pub interrupt: Arc<InterruptFlag>,
    pub demuxer: Demuxer,
    pub track: VideoTrack,
    pub frame_rate: f32,
    pub duration: f64,
    pub timeline: FrameTimeline,
    pub audio_metadata: Option<VideoAudioMetadata>,
}

impl OpenedAv1Track {
    /// Open `source`, assert an AV1-compatible track, run `validate_track`,
    /// and initialize timing from the first packet.
    pub fn open_with(
        source: Arc<dyn VideoSource>,
        backend_name: &str,
        validate_track: impl FnOnce(&VideoTrack) -> Result<(), VideoError>,
    ) -> Result<Self, VideoError> {
        let interrupt = Arc::new(InterruptFlag::default());
        let mut demuxer = Demuxer::open(source, Arc::clone(&interrupt))?;
        let track = demuxer.video().clone();
        if !matches!(track.codec, VideoCodec::Av1 | VideoCodec::Other(_)) {
            return Err(VideoError::Unsupported(format!(
                "{backend_name} decodes AV1, not {}",
                track.codec
            )));
        }
        validate_track(&track)?;
        let first = demuxer.peek_video_packet()?;
        let frame_duration = first
            .and_then(|packet| packet.duration)
            .filter(|duration| duration.is_finite() && *duration > 0.0);
        let origin = first.and_then(|packet| packet.pts).unwrap_or(0.0);
        let frame_rate = frame_duration.map_or(FrameTimeline::FALLBACK_FRAME_RATE, |duration| (1.0 / duration) as f32);
        let timeline = FrameTimeline::new(frame_rate, origin);
        let duration = timeline.track_duration(demuxer.duration().unwrap_or(0.0));
        let audio_metadata = demuxer.audio().map(|track| track.metadata.clone());
        Ok(Self {
            interrupt,
            demuxer,
            track,
            frame_rate,
            duration,
            timeline,
            audio_metadata,
        })
    }

    /// Open `source` without extra track validation prior to packet timing initialization.
    pub fn open(source: Arc<dyn VideoSource>, backend_name: &str) -> Result<Self, VideoError> {
        Self::open_with(source, backend_name, |_| Ok(()))
    }
}

/// Convert H.273 / CICP matrix coefficients (`matrix`) with dimension fallback when unspecified (2),
/// clamping unknown codes to [`ColorMatrix::Bt709`].
pub fn cicp_matrix_or_bt709(matrix: u32, width: u32, height: u32) -> ColorMatrix {
    match matrix {
        4..=7 => ColorMatrix::Bt601,
        2 if width < 1280 && height <= 576 => ColorMatrix::Bt601,
        _ => ColorMatrix::Bt709,
    }
}

/// Convert H.273 / CICP color primaries code to [`ColorPrimaries`].
pub fn cicp_primaries(primaries: u32) -> ColorPrimaries {
    match primaries {
        4..=7 | 22 => ColorPrimaries::Bt601,
        9 => ColorPrimaries::Bt2020,
        _ => ColorPrimaries::Bt709,
    }
}

/// Convert H.273 / CICP transfer characteristics code, rejecting HDR PQ (16) and HLG (18).
pub fn cicp_transfer(transfer: u32) -> Result<TransferFunction, VideoError> {
    match transfer {
        16 => Err(hdr_transfer_error("SMPTE ST 2084 (PQ)")),
        18 => Err(hdr_transfer_error("ARIB STD-B67 (HLG)")),
        4 => Ok(TransferFunction::Gamma22),
        5 => Ok(TransferFunction::Gamma28),
        8 => Ok(TransferFunction::Linear),
        _ => Ok(TransferFunction::Srgb),
    }
}

/// Build [`FrameColor`] from CICP codes using [`cicp_matrix_or_bt709`] for matrix fallback.
pub fn cicp_frame_color(
    matrix: u32,
    full_range: bool,
    primaries: u32,
    transfer: u32,
    width: u32,
    height: u32,
) -> Result<FrameColor, VideoError> {
    Ok(FrameColor {
        matrix: cicp_matrix_or_bt709(matrix, width, height),
        range: if full_range {
            ColorRange::Full
        } else {
            ColorRange::Limited
        },
        primaries: cicp_primaries(primaries),
        transfer: cicp_transfer(transfer)?,
    })
}

fn hdr_transfer_error(name: &str) -> VideoError {
    VideoError::Unsupported(format!(
        "high dynamic range video is not supported: this source signals the {name} transfer \
         function, which carries absolute luminance an SDR surface cannot show"
    ))
}
