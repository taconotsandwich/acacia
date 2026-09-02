use std::fmt;

use crate::capability::{DecoderCapability, FfmpegRequirements};

const CANONICAL_VIDEO_REQUIREMENTS: FfmpegRequirements =
    FfmpegRequirements::new(&[DecoderCapability::Av1], &["libsvtav1"], &["webm"]);
const CANONICAL_AUDIO_VIDEO_REQUIREMENTS: FfmpegRequirements = FfmpegRequirements::new(
    &[DecoderCapability::Av1, DecoderCapability::Opus],
    &["libsvtav1", "libopus"],
    &["webm"],
);
const CANONICAL_MUTATED_REQUIREMENTS: FfmpegRequirements =
    FfmpegRequirements::new(&[], &["libsvtav1"], &["webm"]);

/// Canonical coded width for fixtures whose purpose is unrelated to size.
pub(super) const DEFAULT_WIDTH: u32 = 64;
/// Canonical coded height for fixtures whose purpose is unrelated to size.
pub(super) const DEFAULT_HEIGHT: u32 = 64;

/// Component precision requested from the AV1 encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BitDepth {
    /// Eight bits per luma or chroma sample.
    Eight,
}

impl BitDepth {
    /// Return the numeric precision written to the manifest.
    pub(super) const fn bits(self) -> u8 {
        match self {
            Self::Eight => 8,
        }
    }
}

/// Luma and chroma range signalled by the encoded frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ColorRange {
    /// Studio-range video levels.
    Limited,
    /// Full-range sample levels.
    Full,
}

impl fmt::Display for ColorRange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Limited => "limited",
            Self::Full => "full",
        })
    }
}

/// Colour-primary family signalled by the encoded frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ColorPrimaries {
    /// SMPTE 170M primaries used for the BT.601-family fixture.
    Bt601,
    /// BT.709 high-definition primaries.
    Bt709,
}

impl fmt::Display for ColorPrimaries {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Bt601 => "BT.601",
            Self::Bt709 => "BT.709",
        })
    }
}

/// AV1 prediction structure selected for a fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prediction {
    /// Low-delay coding without deliberate presentation reuse.
    LowDelay,
    /// Random-access coding that emits AV1 `show_existing_frame` headers.
    ShowExistingFrames,
}

impl fmt::Display for Prediction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LowDelay => formatter.write_str("low delay; no deliberate reordering"),
            Self::ShowExistingFrames => formatter.write_str(
                "AV1 show_existing_frame reuses a frame decoded earlier; AV1 has no B-frames",
            ),
        }
    }
}

/// Deliberate post-mux damage applied to an otherwise valid file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mutation {
    /// End the file partway through a structurally located codec payload.
    TruncateInsidePacket,
    /// Invert coded-frame bytes while retaining the complete container.
    DamagePacketPayload,
}

impl fmt::Display for Mutation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TruncateInsidePacket => "file ends halfway through a video packet payload",
            Self::DamagePacketPayload => {
                "bytes inside a video packet payload are inverted; container headers remain intact"
            }
        })
    }
}

/// Presentation time and duration requested for one input frame.
#[derive(Clone, Debug)]
pub(super) struct FrameTiming {
    /// Presentation timestamp in the generator's millisecond time base.
    pub(super) pts_ms: i64,
    /// Intended frame duration in milliseconds.
    pub(super) duration_ms: i64,
}

/// Complete set of controls used to synthesize one AV1 stream.
#[derive(Clone, Debug)]
pub(super) struct VideoSpec {
    /// Initial coded width in pixels.
    pub(super) width: u32,
    /// Initial coded height in pixels.
    pub(super) height: u32,
    /// Ordered input-frame presentation timings.
    pub(super) frames: Vec<FrameTiming>,
    /// Distance between forced keyframes.
    pub(super) gop: u32,
    /// Component precision supplied to the encoder.
    pub(super) bit_depth: BitDepth,
    /// Signalled sample range.
    pub(super) range: ColorRange,
    /// Signalled colour primaries.
    pub(super) primaries: ColorPrimaries,
    /// Horizontal-to-vertical pixel aspect ratio.
    pub(super) pixel_aspect_ratio: (i32, i32),
    /// Optional clockwise presentation rotation stored in the container.
    pub(super) rotation_degrees_clockwise: Option<u16>,
    /// Prediction structure used to exercise presentation reuse.
    pub(super) prediction: Prediction,
    /// Optional real mid-stream coded-size change.
    pub(super) dynamic_resize: Option<DynamicResize>,
}

impl VideoSpec {
    /// Whether this fixture needs geometry written into its WebM Video element.
    ///
    /// Square pixels and no rotation are the WebM defaults, so a fixture
    /// carrying neither writes nothing and never needs its container edited.
    pub(super) fn needs_display_geometry(&self) -> bool {
        self.pixel_aspect_ratio != (1, 1) || self.rotation_degrees_clockwise.is_some()
    }
}

/// One SVT-AV1 resize event expressed in encoder-native controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DynamicResize {
    /// Zero-based input frame at which the new dimensions begin.
    pub(super) event_frame: usize,
    /// SVT denominator where eight represents the original dimension.
    pub(super) denominator: u8,
}

/// Synthetic PCM timeline and channel layout supplied to libopus.
#[derive(Clone, Copy, Debug)]
pub(super) struct AudioSpec {
    /// Number of interleaved PCM channels.
    pub(super) channels: u16,
    /// First PCM frame timestamp in milliseconds.
    pub(super) start_ms: i64,
    /// Requested PCM signal duration in milliseconds.
    pub(super) duration_ms: u32,
}

/// Named fixture purpose and every parameter needed to reproduce it.
#[derive(Clone, Debug)]
pub(super) struct FixtureSpec {
    /// Property-oriented output file name.
    pub(super) file: &'static str,
    /// Plain-language reason this fixture belongs in the matrix.
    pub(super) purpose: &'static str,
    /// AV1 stream controls.
    pub(super) video: VideoSpec,
    /// Optional Opus stream controls; `None` means no audio track exists.
    pub(super) audio: Option<AudioSpec>,
    /// Optional structural corruption applied after muxing.
    pub(super) mutation: Option<Mutation>,
    /// Size of the deliberately oversized comment value.
    pub(super) metadata_payload_bytes: usize,
    /// Whether the muxer must use an unknown-size Segment for structural rewriting.
    pub(super) container_live_mode: bool,
    /// Host FFmpeg components needed to regenerate and inspect this fixture.
    pub(super) ffmpeg_requirements: FfmpegRequirements,
}

/// Expected importer outcome for one author-media source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuthorMediaDisposition {
    /// FFmpeg can turn the source into the runtime profile.
    Transcode,
    /// The source is not video and must produce an actionable refusal.
    Reject,
}

impl fmt::Display for AuthorMediaDisposition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Transcode => "transcode",
            Self::Reject => "reject",
        })
    }
}

/// Media shape selected for one author-facing fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuthorMediaKind {
    /// H.264 pictures and AAC sound in an ISO base-media container.
    H264AacMp4,
    /// VP9 pictures and Opus sound in WebM.
    Vp9OpusWebM,
    /// HEVC pictures without a soundtrack in MP4.
    HevcMp4,
    /// A multi-frame GIF animation.
    AnimatedGif,
    /// Opus audio in WebM with no video track.
    AudioOnlyWebM,
    /// AV1 Main-profile 10-bit 4:2:0 pictures in WebM.
    TenBitAv1WebM,
    /// VP9 and Opus WebM content stored under an MP4 suffix.
    WebMNamedMp4,
}

impl AuthorMediaKind {
    /// Container established by probing the bytes.
    pub(super) const fn container(self) -> &'static str {
        match self {
            Self::H264AacMp4 | Self::HevcMp4 => "MP4",
            Self::AnimatedGif => "GIF",
            Self::Vp9OpusWebM | Self::AudioOnlyWebM | Self::TenBitAv1WebM | Self::WebMNamedMp4 => {
                "WebM"
            }
        }
    }

    /// Video codec established by probing the bytes, when one exists.
    pub(super) const fn video_codec(self) -> Option<&'static str> {
        match self {
            Self::H264AacMp4 => Some("H.264"),
            Self::Vp9OpusWebM | Self::WebMNamedMp4 => Some("VP9"),
            Self::HevcMp4 => Some("HEVC"),
            Self::AnimatedGif => Some("GIF"),
            Self::AudioOnlyWebM => None,
            Self::TenBitAv1WebM => Some("AV1"),
        }
    }

    /// Audio codec established by probing the bytes, when one exists.
    pub(super) const fn audio_codec(self) -> Option<&'static str> {
        match self {
            Self::H264AacMp4 => Some("AAC"),
            Self::Vp9OpusWebM | Self::AudioOnlyWebM | Self::WebMNamedMp4 => Some("Opus"),
            Self::HevcMp4 | Self::AnimatedGif | Self::TenBitAv1WebM => None,
        }
    }
}

/// One small source an author can hand to the import pipeline.
#[derive(Clone, Debug)]
pub(super) struct AuthorMediaSpec {
    /// Path relative to the shared fixture directory.
    pub(super) file: &'static str,
    /// Plain-language reason this source belongs in the importer matrix.
    pub(super) purpose: &'static str,
    /// Codec and container recipe used to produce the bytes.
    pub(super) kind: AuthorMediaKind,
    /// Whether the importer must transcode or refuse this source.
    pub(super) disposition: AuthorMediaDisposition,
    /// Named engine-profile refusal, present only for a decodable noncanonical profile.
    pub(super) engine_refusal: Option<&'static str>,
    /// Host FFmpeg components needed to regenerate and inspect this source.
    pub(super) ffmpeg_requirements: FfmpegRequirements,
}

impl FixtureSpec {
    fn new(file: &'static str, purpose: &'static str) -> Self {
        Self {
            file,
            purpose,
            video: default_video(1),
            audio: None,
            mutation: None,
            metadata_payload_bytes: 0,
            container_live_mode: false,
            ffmpeg_requirements: CANONICAL_VIDEO_REQUIREMENTS,
        }
    }

    /// Whether rav1d is expected to produce eight-bit decoded planes.
    ///
    /// A fixture carrying a deliberately oversized comment is turned away by
    /// the runtime's container guard before a decoder is ever built, so it has
    /// no decoded output to store and its refusal is the evidence instead.
    pub(super) fn has_decoded_reference(&self) -> bool {
        self.video.bit_depth == BitDepth::Eight
            && self.mutation.is_none()
            && self.metadata_payload_bytes == 0
    }

    fn set_audio(&mut self, audio: AudioSpec) {
        self.audio = Some(audio);
        self.ffmpeg_requirements = CANONICAL_AUDIO_VIDEO_REQUIREMENTS;
    }
}

/// Return every small profile intended to be checked into the repository.
pub(super) fn checked_in_specs() -> Vec<FixtureSpec> {
    let silent = FixtureSpec::new(
        "silent.webm",
        "Proves that a canonical video can have no audio track at all.",
    );

    let mut variable = FixtureSpec::new(
        "variable_frame_rate.webm",
        "Carries unequal frame durations so timing cannot pass by assuming one rate.",
    );
    variable.video.frames = vec![timing(0, 20), timing(20, 50)];

    let mut reordered = FixtureSpec::new(
        "reordered_presentation.webm",
        "Makes decode work happen ahead of presentation through AV1 show_existing_frame.",
    );
    reordered.video = default_video(5);
    reordered.video.prediction = Prediction::ShowExistingFrames;

    let mut long_gop = FixtureSpec::new(
        "long_gop.webm",
        "Places keyframes 30 frames apart across 90 frames so seeking must decode forward.",
    );
    long_gop.video = constant_video(90, 33);
    long_gop.video.gop = 30;

    let mut rotated = FixtureSpec::new(
        "rotated.webm",
        "Carries a clockwise quarter-turn in WebM track metadata.",
    );
    rotated.video.rotation_degrees_clockwise = Some(90);

    let mut non_square = FixtureSpec::new(
        "non_square_pixels.webm",
        "Carries a 2:1 pixel aspect ratio through WebM display dimensions.",
    );
    non_square.video.pixel_aspect_ratio = (2, 1);

    let mut dynamic = FixtureSpec::new(
        "dynamic_resolution.webm",
        "Changes the coded picture from 128x128 to 64x64 inside one AV1 sequence.",
    );
    dynamic.video = constant_video(2, 100);
    dynamic.video.width = 128;
    dynamic.video.height = 128;
    dynamic.video.prediction = Prediction::ShowExistingFrames;
    dynamic.video.dynamic_resize = Some(DynamicResize {
        event_frame: 1,
        denominator: 16,
    });

    let mut audio_leading = FixtureSpec::new(
        "audio_leading_video.webm",
        "Starts Opus before the first video presentation timestamp.",
    );
    shift_video(&mut audio_leading.video, 100);
    audio_leading.set_audio(AudioSpec {
        channels: 2,
        start_ms: 0,
        duration_ms: 20,
    });

    let mut audio_trailing = FixtureSpec::new(
        "audio_trailing_video.webm",
        "Starts Opus after the first video presentation timestamp.",
    );
    audio_trailing.set_audio(AudioSpec {
        channels: 2,
        start_ms: 100,
        duration_ms: 20,
    });

    let mut mono = FixtureSpec::new(
        "mono_audio.webm",
        "Carries one Opus channel so mono routing is measured directly.",
    );
    mono.set_audio(AudioSpec {
        channels: 1,
        ..stereo_audio()
    });

    let mut stereo = FixtureSpec::new(
        "stereo_audio.webm",
        "Carries two Opus channels and serves as the ordinary canonical profile.",
    );
    stereo.video = default_video(3);
    stereo.set_audio(AudioSpec {
        duration_ms: 120,
        ..stereo_audio()
    });

    let mut surround = FixtureSpec::new(
        "surround_5_1_audio.webm",
        "Carries six Opus channels in the standard 5.1 mapping family.",
    );
    surround.set_audio(AudioSpec {
        channels: 6,
        ..stereo_audio()
    });

    let limited = FixtureSpec::new(
        "limited_range.webm",
        "Signals studio-limited luma and chroma sample range in AV1.",
    );

    let mut full = FixtureSpec::new(
        "full_range.webm",
        "Signals full luma and chroma sample range in AV1.",
    );
    full.video.range = ColorRange::Full;

    let mut bt601 = FixtureSpec::new(
        "bt601_primaries.webm",
        "Signals standard-definition BT.601-family colour primaries in AV1.",
    );
    bt601.video.primaries = ColorPrimaries::Bt601;

    let bt709 = FixtureSpec::new(
        "bt709_primaries.webm",
        "Signals BT.709 colour primaries in AV1 rather than relying on a default.",
    );

    let mut truncated = FixtureSpec::new(
        "truncated.webm",
        "Ends inside a video packet after a valid WebM header and earlier packets.",
    );
    truncated.video = default_video(2);
    truncated.mutation = Some(Mutation::TruncateInsidePacket);
    truncated.container_live_mode = true;
    truncated.ffmpeg_requirements = CANONICAL_MUTATED_REQUIREMENTS;

    let mut damaged = FixtureSpec::new(
        "damaged.webm",
        "Corrupts coded bytes inside a packet while leaving the WebM header intact.",
    );
    damaged.video = default_video(2);
    damaged.mutation = Some(Mutation::DamagePacketPayload);
    damaged.ffmpeg_requirements = CANONICAL_MUTATED_REQUIREMENTS;

    let mut oversized = FixtureSpec::new(
        "oversized_metadata.webm",
        "Places 128 KiB of container metadata ahead of a much smaller video payload.",
    );
    oversized.metadata_payload_bytes = 128 * 1024;

    let mut hardware = FixtureSpec::new(
        "hardware_decode_256.webm",
        "Exercises AV1 hardware decode above an ordinary 128x128 minimum coded extent.",
    );
    hardware.video = default_video(6);
    hardware.video.width = 256;
    hardware.video.height = 256;
    hardware.video.prediction = Prediction::ShowExistingFrames;
    hardware.audio = Some(AudioSpec {
        duration_ms: 240,
        ..stereo_audio()
    });

    vec![
        silent,
        variable,
        reordered,
        long_gop,
        rotated,
        non_square,
        dynamic,
        audio_leading,
        audio_trailing,
        mono,
        stereo,
        surround,
        limited,
        full,
        bt601,
        bt709,
        truncated,
        damaged,
        oversized,
        hardware,
    ]
}

/// Return the author media checked in beside, but kept out of, the runtime matrix.
pub(super) fn author_media_specs() -> Vec<AuthorMediaSpec> {
    vec![
        AuthorMediaSpec {
            file: "author/h264_aac.mp4",
            purpose: "Represents the H.264 and AAC MP4 most commonly dragged into an editor.",
            kind: AuthorMediaKind::H264AacMp4,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::H264],
                &["libx264", "aac"],
                &["mp4"],
            ),
        },
        AuthorMediaSpec {
            file: "author/vp9_opus.webm",
            purpose: "Proves WebM is inspected for VP9 rather than assumed to contain AV1.",
            kind: AuthorMediaKind::Vp9OpusWebM,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Vp9],
                &["libvpx-vp9", "libopus"],
                &["webm"],
            ),
        },
        AuthorMediaSpec {
            file: "author/hevc.mp4",
            purpose: "Exercises HEVC author media while recording when libx265 is unavailable.",
            kind: AuthorMediaKind::HevcMp4,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Hevc],
                &["libx265"],
                &["mp4"],
            ),
        },
        AuthorMediaSpec {
            file: "author/animated.gif",
            purpose: "Carries multiple GIF frames so animation is not mistaken for one still image.",
            kind: AuthorMediaKind::AnimatedGif,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Gif],
                &["gif"],
                &["gif"],
            ),
        },
        AuthorMediaSpec {
            file: "author/audio_only.webm",
            purpose: "Carries Opus in a WebM container but deliberately has no video track.",
            kind: AuthorMediaKind::AudioOnlyWebM,
            disposition: AuthorMediaDisposition::Reject,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(&[], &["libopus"], &["webm"]),
        },
        AuthorMediaSpec {
            file: "author/ten_bit_av1.webm",
            purpose: "Carries AV1 Main-profile 10-bit 4:2:0 author video for import-time conversion.",
            kind: AuthorMediaKind::TenBitAv1WebM,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: Some(
                "AV1 Main profile at 10-bit 4:2:0 is refused because every engine backend publishes only 8-bit 4:2:0 planes; preserving it would defer a guaranteed failure to runtime",
            ),
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Av1],
                &["libsvtav1"],
                &["webm"],
            ),
        },
        AuthorMediaSpec {
            file: "author/webm_content.mp4",
            purpose: "Stores VP9 and Opus WebM bytes under an MP4 suffix so content must outrank the name.",
            kind: AuthorMediaKind::WebMNamedMp4,
            disposition: AuthorMediaDisposition::Transcode,
            engine_refusal: None,
            ffmpeg_requirements: FfmpegRequirements::new(
                &[DecoderCapability::Vp9],
                &["libvpx-vp9", "libopus"],
                &["webm"],
            ),
        },
    ]
}

/// Return the 1080p and 4K profiles generated only on explicit request.
pub(super) fn large_specs() -> Vec<FixtureSpec> {
    [
        (
            "full_hd.webm",
            "Generates a 1920x1080 coded frame on demand for allocation and upload tests.",
            1920,
            1080,
        ),
        (
            "ultra_hd.webm",
            "Generates a 3840x2160 coded frame on demand without storing it in the repository.",
            3840,
            2160,
        ),
    ]
    .into_iter()
    .map(|(file, purpose, width, height)| {
        let mut spec = FixtureSpec::new(file, purpose);
        spec.video = default_video(1);
        spec.video.width = width;
        spec.video.height = height;
        spec
    })
    .collect()
}

fn default_video(frames: usize) -> VideoSpec {
    constant_video(frames, 40)
}

fn constant_video(frames: usize, duration_ms: i64) -> VideoSpec {
    VideoSpec {
        width: DEFAULT_WIDTH,
        height: DEFAULT_HEIGHT,
        frames: (0..frames)
            .map(|index| timing(index as i64 * duration_ms, duration_ms))
            .collect(),
        gop: 30,
        bit_depth: BitDepth::Eight,
        range: ColorRange::Limited,
        primaries: ColorPrimaries::Bt709,
        pixel_aspect_ratio: (1, 1),
        rotation_degrees_clockwise: None,
        prediction: Prediction::LowDelay,
        dynamic_resize: None,
    }
}

fn stereo_audio() -> AudioSpec {
    AudioSpec {
        channels: 2,
        start_ms: 0,
        duration_ms: 20,
    }
}

fn timing(pts_ms: i64, duration_ms: i64) -> FrameTiming {
    FrameTiming {
        pts_ms,
        duration_ms,
    }
}

fn shift_video(video: &mut VideoSpec, offset_ms: i64) {
    for frame in &mut video.frames {
        frame.pts_ms += offset_ms;
    }
}
