use std::collections::BTreeSet;
use std::ffi::CString;
use std::fmt;
use std::process::Command;

use ffmpeg_next as ff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DecoderCapability {
    Av1,
    Opus,
    H264,
    Vp9,
    Hevc,
    Gif,
}

impl DecoderCapability {
    fn codec(self) -> ff::codec::Id {
        match self {
            Self::Av1 => ff::codec::Id::AV1,
            Self::Opus => ff::codec::Id::OPUS,
            Self::H264 => ff::codec::Id::H264,
            Self::Vp9 => ff::codec::Id::VP9,
            Self::Hevc => ff::codec::Id::HEVC,
            Self::Gif => ff::codec::Id::GIF,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Av1 => "AV1",
            Self::Opus => "Opus",
            Self::H264 => "H.264",
            Self::Vp9 => "VP9",
            Self::Hevc => "HEVC",
            Self::Gif => "GIF",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct FfmpegRequirements {
    pub(super) decoders: &'static [DecoderCapability],
    pub(super) encoders: &'static [&'static str],
    pub(super) muxers: &'static [&'static str],
}

impl FfmpegRequirements {
    pub(super) const fn new(
        decoders: &'static [DecoderCapability],
        encoders: &'static [&'static str],
        muxers: &'static [&'static str],
    ) -> Self {
        Self {
            decoders,
            encoders,
            muxers,
        }
    }

    pub(super) fn missing(self, capabilities: &impl FfmpegCapabilities) -> Vec<MissingCapability> {
        let mut missing = Vec::new();
        for decoder in self.decoders {
            if !capabilities.has_decoder(*decoder) {
                missing.push(MissingCapability::new(
                    CapabilityKind::Decoder,
                    decoder.name(),
                ));
            }
        }
        for encoder in self.encoders {
            if !capabilities.has_encoder(encoder) {
                missing.push(MissingCapability::new(CapabilityKind::Encoder, encoder));
            }
        }
        for muxer in self.muxers {
            if !capabilities.has_muxer(muxer) {
                missing.push(MissingCapability::new(CapabilityKind::Muxer, muxer));
            }
        }
        missing
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CapabilityKind {
    Decoder,
    Encoder,
    Muxer,
}

impl fmt::Display for CapabilityKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Decoder => "decoder",
            Self::Encoder => "encoder",
            Self::Muxer => "muxer",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MissingCapability {
    kind: CapabilityKind,
    name: &'static str,
}

impl MissingCapability {
    const fn new(kind: CapabilityKind, name: &'static str) -> Self {
        Self { kind, name }
    }

    #[cfg(test)]
    pub(super) fn is_decoder(self, decoder: DecoderCapability) -> bool {
        self.kind == CapabilityKind::Decoder && self.name == decoder.name()
    }
}

impl fmt::Display for MissingCapability {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.kind, self.name)
    }
}

pub(super) fn missing_capabilities_reason(missing: &[MissingCapability]) -> String {
    let capabilities = missing
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "missing host FFmpeg {}: {capabilities}",
        if missing.len() == 1 {
            "capability"
        } else {
            "capabilities"
        }
    )
}

pub(super) fn regeneration_summary(
    label: &str,
    regenerated: &[String],
    declined: &[String],
) -> String {
    format!(
        "{label} regeneration -- regenerated: {}; declined for missing host capability: {}",
        rendered_list(regenerated),
        rendered_list(declined)
    )
}

#[cfg(test)]
pub(super) fn report_test_summary(summary: &str) {
    use std::io::Write as _;

    let mut stderr = std::io::stderr().lock();
    writeln!(stderr, "{summary}").expect("write fixture summary to stderr");
}

fn rendered_list(values: &[String]) -> String {
    if values.is_empty() {
        "none".to_owned()
    } else {
        values.join(", ")
    }
}

pub(super) trait FfmpegCapabilities {
    fn has_decoder(&self, decoder: DecoderCapability) -> bool;
    fn has_encoder(&self, encoder: &str) -> bool;
    fn has_muxer(&self, muxer: &str) -> bool;
}

pub(super) struct LinkedFfmpegCapabilities;

impl FfmpegCapabilities for LinkedFfmpegCapabilities {
    fn has_decoder(&self, decoder: DecoderCapability) -> bool {
        ff::decoder::find(decoder.codec()).is_some()
    }

    fn has_encoder(&self, encoder: &str) -> bool {
        ff::encoder::find_by_name(encoder).is_some()
    }

    fn has_muxer(&self, muxer: &str) -> bool {
        let Ok(muxer) = CString::new(muxer) else {
            return false;
        };
        // SAFETY: the name is a live NUL-terminated string and both optional
        // filename and MIME-type inputs are deliberately null.
        unsafe {
            !ff::ffi::av_guess_format(muxer.as_ptr(), std::ptr::null(), std::ptr::null()).is_null()
        }
    }
}

pub(super) struct ExecutableFfmpegCapabilities {
    encoders: BTreeSet<String>,
    muxers: BTreeSet<String>,
}

impl ExecutableFfmpegCapabilities {
    pub(super) fn probe() -> Result<Self, String> {
        Ok(Self {
            encoders: ffmpeg_encoders()?,
            muxers: ffmpeg_muxers()?,
        })
    }
}

impl FfmpegCapabilities for ExecutableFfmpegCapabilities {
    fn has_decoder(&self, decoder: DecoderCapability) -> bool {
        LinkedFfmpegCapabilities.has_decoder(decoder)
    }

    fn has_encoder(&self, encoder: &str) -> bool {
        self.encoders.contains(encoder)
    }

    fn has_muxer(&self, muxer: &str) -> bool {
        self.muxers.contains(muxer)
    }
}

fn ffmpeg_encoders() -> Result<BTreeSet<String>, String> {
    let stdout = ffmpeg_listing("-encoders")?;
    let encoders = stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let flags = fields.next()?;
            let name = fields.next()?;
            (flags.len() == 6
                && matches!(flags.as_bytes().first(), Some(b'V' | b'A' | b'S'))
                && name != "=")
                .then(|| name.to_owned())
        })
        .collect::<BTreeSet<_>>();
    if encoders.is_empty() {
        return Err("ffmpeg -encoders reported no named encoders".to_owned());
    }
    Ok(encoders)
}

fn ffmpeg_muxers() -> Result<BTreeSet<String>, String> {
    let stdout = ffmpeg_listing("-muxers")?;
    let muxers = stdout
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let flags = fields.next()?;
            let name = fields.next()?;
            (flags.len() <= 2 && flags.contains('E') && name != "=").then(|| name.to_owned())
        })
        .collect::<BTreeSet<_>>();
    if muxers.is_empty() {
        return Err("ffmpeg -muxers reported no named muxers".to_owned());
    }
    Ok(muxers)
}

fn ffmpeg_listing(option: &str) -> Result<String, String> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", option])
        .output()
        .map_err(|error| format!("run ffmpeg {option}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "ffmpeg {option} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("ffmpeg {option} was not UTF-8: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct KnownCapabilities {
        decoders: Vec<DecoderCapability>,
        encoders: Vec<&'static str>,
        muxers: Vec<&'static str>,
    }

    impl FfmpegCapabilities for KnownCapabilities {
        fn has_decoder(&self, decoder: DecoderCapability) -> bool {
            self.decoders.contains(&decoder)
        }

        fn has_encoder(&self, encoder: &str) -> bool {
            self.encoders.contains(&encoder)
        }

        fn has_muxer(&self, muxer: &str) -> bool {
            self.muxers.contains(&muxer)
        }
    }

    #[test]
    fn missing_capabilities_name_each_kind() {
        let requirements =
            FfmpegRequirements::new(&[DecoderCapability::H264], &["libx264", "aac"], &["mp4"]);
        let capabilities = KnownCapabilities {
            decoders: Vec::new(),
            encoders: vec!["aac"],
            muxers: Vec::new(),
        };

        let missing = requirements.missing(&capabilities);

        assert_eq!(
            missing_capabilities_reason(&missing),
            "missing host FFmpeg capabilities: decoder H.264, encoder libx264, muxer mp4"
        );
    }

    #[test]
    fn regeneration_summary_distinguishes_hosts() {
        let regenerated = vec!["author/vp9_opus.webm".to_owned()];
        let declined = vec![
            "author/h264_aac.mp4 (encoder libx264)".to_owned(),
            "author/hevc.mp4 (encoder libx265)".to_owned(),
        ];

        assert_eq!(
            regeneration_summary("author fixture", &regenerated, &declined),
            "author fixture regeneration -- regenerated: author/vp9_opus.webm; declined for missing host capability: author/h264_aac.mp4 (encoder libx264), author/hevc.mp4 (encoder libx265)"
        );
    }

    #[test]
    fn absent_x264_and_x265_decline_only_their_author_fixtures() {
        let capabilities = KnownCapabilities {
            decoders: vec![
                DecoderCapability::Av1,
                DecoderCapability::Opus,
                DecoderCapability::H264,
                DecoderCapability::Vp9,
                DecoderCapability::Hevc,
                DecoderCapability::Gif,
            ],
            encoders: vec!["aac", "libvpx-vp9", "libopus", "gif", "libsvtav1"],
            muxers: vec!["mp4", "webm", "gif"],
        };
        let declined = crate::spec::author_media_specs()
            .into_iter()
            .filter_map(|spec| {
                let missing = spec.ffmpeg_requirements.missing(&capabilities);
                (!missing.is_empty())
                    .then(|| format!("{} ({})", spec.file, missing_capabilities_reason(&missing)))
            })
            .collect::<Vec<_>>();

        assert_eq!(
            declined,
            [
                "author/h264_aac.mp4 (missing host FFmpeg capability: encoder libx264)",
                "author/hevc.mp4 (missing host FFmpeg capability: encoder libx265)",
            ]
        );
    }
}
