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
    let requirements = FfmpegRequirements::new(&[DecoderCapability::H264], &["libx264", "aac"], &["mp4"]);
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
            (!missing.is_empty()).then(|| format!("{} ({})", spec.file, missing_capabilities_reason(&missing)))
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

#[test]
fn linked_capabilities_reject_missing_encoder() {
    ff::init().expect("initialize FFmpeg");
    assert!(!LinkedFfmpegCapabilities.has_encoder("acacia_nonexistent_encoder"));
}

#[test]
fn ffmpeg_muxers_list_includes_webm() {
    let muxers = ffmpeg_muxers().expect("list host ffmpeg muxers");
    assert!(muxers.contains("webm"), "expected webm muxer in {muxers:?}");
}
