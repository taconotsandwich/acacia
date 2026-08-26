use super::*;

#[test]
fn backend_codec_names_map_onto_the_engine_vocabulary() {
    for (name, expected) in [
        ("av1", VideoCodec::Av1),
        ("AV1", VideoCodec::Av1),
        ("libdav1d", VideoCodec::Av1),
        ("h264", VideoCodec::H264),
        ("libx264", VideoCodec::H264),
        ("hevc", VideoCodec::Hevc),
        ("vp9", VideoCodec::Vp9),
        ("gif", VideoCodec::Gif),
    ] {
        assert_eq!(VideoCodec::from_backend_name(name), expected, "{name}");
    }
}

#[test]
fn an_unmodelled_codec_keeps_its_name_instead_of_becoming_unknown() {
    // The importer has to tell somebody what it refused, so the backend's own
    // word for it is the one thing that must survive.
    let codec = VideoCodec::from_backend_name("prores");
    assert_eq!(codec, VideoCodec::Other("prores".into()));
    assert_eq!(codec.as_str(), "prores");
    assert_eq!(codec.to_string(), "prores");
}

#[test]
fn only_the_canonical_codec_is_playable() {
    assert!(VideoCodec::Av1.is_playable());
    for codec in [
        VideoCodec::H264,
        VideoCodec::Hevc,
        VideoCodec::Vp8,
        VideoCodec::Vp9,
        VideoCodec::Gif,
        VideoCodec::Mjpeg,
        VideoCodec::Other("prores".into()),
    ] {
        assert!(!codec.is_playable(), "{codec} must not reach a player");
    }
}

#[test]
fn a_family_demuxer_name_resolves_to_the_canonical_container() {
    // FFmpeg opens both kinds of file with one demuxer and names both.
    assert_eq!(
        VideoContainer::from_backend_name("matroska,webm"),
        VideoContainer::WebM
    );
    assert_eq!(
        VideoContainer::from_backend_name("mov,mp4,m4a,3gp,3g2,mj2"),
        VideoContainer::Mp4
    );
}

#[test]
fn a_backend_that_names_one_container_is_taken_at_its_word() {
    for (name, expected) in [
        ("webm", VideoContainer::WebM),
        ("matroska", VideoContainer::Matroska),
        ("mp4", VideoContainer::Mp4),
        ("ogg", VideoContainer::Ogg),
        ("avi", VideoContainer::Avi),
        ("gif", VideoContainer::Gif),
    ] {
        assert_eq!(VideoContainer::from_backend_name(name), expected, "{name}");
    }
}

#[test]
fn an_unmodelled_container_keeps_its_name() {
    let container = VideoContainer::from_backend_name("Flv");
    assert_eq!(container, VideoContainer::Other("Flv".into()));
    assert_eq!(container.as_str(), "Flv");
}

#[test]
fn backend_audio_codec_names_map_onto_the_engine_vocabulary() {
    for (name, expected) in [
        ("opus", VideoAudioCodec::Opus),
        ("libopus", VideoAudioCodec::Opus),
        ("aac", VideoAudioCodec::Aac),
        ("aac_latm", VideoAudioCodec::Aac),
        ("vorbis", VideoAudioCodec::Vorbis),
        ("mp3float", VideoAudioCodec::Mp3),
        ("flac", VideoAudioCodec::Flac),
    ] {
        assert_eq!(VideoAudioCodec::from_backend_name(name), expected, "{name}");
    }
}

#[test]
fn a_pcm_variant_keeps_the_half_of_its_name_that_says_how_to_read_it() {
    // Collapsing the family to one `Pcm` variant would drop the sample format,
    // which is the part import needs to transcode from.
    for name in ["pcm_s16le", "pcm_f32be"] {
        let codec = VideoAudioCodec::from_backend_name(name);
        assert_eq!(codec, VideoAudioCodec::Other(name.into()));
        assert_eq!(codec.as_str(), name);
    }
}

#[test]
fn only_the_canonical_audio_codec_is_playable() {
    assert!(VideoAudioCodec::Opus.is_playable());
    for codec in [
        VideoAudioCodec::Aac,
        VideoAudioCodec::Vorbis,
        VideoAudioCodec::Mp3,
        VideoAudioCodec::Flac,
        VideoAudioCodec::Other("pcm_s16le".into()),
    ] {
        assert!(!codec.is_playable(), "{codec} must not reach a player");
    }
}
