use super::*;

use acacia_video::{VideoAudioCodec, VideoCodec, VideoContainer, VideoError};

/// The canonical profile, which the engine's own backend also decodes -- so
/// these tests say that FFmpeg agrees rather than that it is needed.
///
/// The fixture is read out of `acacia-video`'s tree rather than copied here.
/// The point of a second decoder reading it is that it is the same bytes: a
/// copy that drifted would still pass, and would be saying nothing.
pub(crate) const WEBM: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/stereo_audio.webm");
/// AAC in MP4, which no engine backend decodes. This is the shape of file the
/// editor exists to look at.
pub(crate) const MP4: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/contracts/tiny_av1_aac.mp4");
/// The ordinary profile's generated frame count, recorded in the adjacent manifest.
pub(crate) const WEBM_FRAMES: usize = 3;

#[cfg(target_os = "linux")]
#[test]
fn the_test_executable_does_not_export_the_dav1d_c_abi() {
    use goblin::elf::{Elf, section_header::SHN_UNDEF};

    let executable = std::env::current_exe().expect("resolve the current test executable");
    let bytes = std::fs::read(&executable).expect("read the current test executable");
    let elf = Elf::parse(&bytes).expect("the Linux test executable is valid ELF");
    let mut dav1d_exports = elf
        .dynsyms
        .iter()
        .filter(|symbol| symbol.st_shndx != SHN_UNDEF as usize)
        .filter_map(|symbol| elf.dynstrtab.get_at(symbol.st_name))
        .filter(|name| name.starts_with("dav1d_"))
        .collect::<Vec<_>>();
    dav1d_exports.sort_unstable();
    dav1d_exports.dedup();

    assert!(
        dav1d_exports.is_empty(),
        "the executable exports dav1d C ABI symbols that can shadow libdav1d: {dav1d_exports:?}"
    );
}

#[test]
fn a_probe_reports_the_container_without_decoding_it() {
    let metadata = probe(WEBM).expect("probe succeeds");
    assert_eq!((metadata.width, metadata.height), (64, 64));
    assert_eq!(metadata.codec, VideoCodec::Av1);
    assert_eq!(metadata.container, VideoContainer::WebM);
    let audio = metadata.audio.expect("audio metadata");
    assert_eq!(audio.codec, VideoAudioCodec::Opus);
    assert_eq!(audio.sample_rate, 48_000);
}

/// The importer's question: not "what does this claim to be?" but "does every
/// packet in it actually decode?".
#[test]
fn validation_decodes_the_whole_source_and_still_reports_its_metadata() {
    let metadata = validate(WEBM).expect("every packet decodes");
    assert_eq!((metadata.width, metadata.height), (64, 64));
    assert_eq!(metadata.frame_count, Some(WEBM_FRAMES));
}

#[test]
fn a_poster_frame_is_the_first_frame() {
    let frame = poster_frame_from_bytes(WEBM).expect("first frame decodes");
    assert_eq!((frame.width, frame.height), (64, 64));
    assert!(frame.pts < 0.05, "first frame near t=0, got {}", frame.pts);
}

/// Every path variant reads the file where it lies, so it has to reach the
/// same answer as the byte variant rather than a nearly-identical one.
#[test]
fn the_path_variants_answer_exactly_as_the_byte_variants_do() {
    let dir = std::env::temp_dir().join(format!(
        "acacia-video-ffmpeg-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join("clip.webm");
    std::fs::write(&file, WEBM).expect("write fixture");

    let from_bytes = probe(WEBM).expect("probe bytes");
    let from_path = probe_path(&file).expect("probe path");
    assert_eq!(
        (from_path.width, from_path.height),
        (from_bytes.width, from_bytes.height)
    );
    assert_eq!(from_path.codec, from_bytes.codec);
    assert_eq!(from_path.container, from_bytes.container);

    assert_eq!(
        validate_path(&file).expect("validate path").frame_count,
        validate(WEBM).expect("validate bytes").frame_count
    );
    assert_eq!(
        poster_frame_from_path(&file).expect("poster path").pts,
        poster_frame_from_bytes(WEBM).expect("poster bytes").pts
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// An empty source reaches FFmpeg as a container it cannot identify, which it
/// reports in terms nobody outside a codec can read. Both kinds of source get
/// the engine's own answer instead, and the same one as each other.
#[test]
fn an_empty_source_is_refused_by_name_however_it_arrives() {
    let dir = std::env::temp_dir().join(format!(
        "acacia-video-ffmpeg-empty-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join("empty.webm");
    std::fs::write(&file, b"").expect("write empty file");

    for message in [
        probe(b"").unwrap_err().to_string(),
        validate(b"").unwrap_err().to_string(),
        poster_frame_from_bytes(b"").unwrap_err().to_string(),
        inspect(b"").unwrap_err().to_string(),
        probe_path(&file).unwrap_err().to_string(),
        validate_path(&file).unwrap_err().to_string(),
        poster_frame_from_path(&file).unwrap_err().to_string(),
        inspect_path(&file).unwrap_err().to_string(),
    ] {
        assert!(message.contains("video has no frames"), "{message}");
    }

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn something_that_is_not_a_container_at_all_is_refused() {
    assert!(probe(b"definitely not a video").is_err());
}

#[test]
fn an_absent_input_decoder_is_not_reported_as_broken_media() {
    let unavailable = input_decoder_open_error(
        "video",
        3,
        ffmpeg_next::codec::Id::HEVC,
        "open decoder",
        ffmpeg_next::Error::DecoderNotFound,
    );
    assert!(
        matches!(
            &unavailable,
            VideoError::Unsupported(message)
                if message == "video stream 3: no decoder for hevc is available in this FFmpeg build"
        ),
        "{unavailable}"
    );

    let broken = input_decoder_open_error(
        "video",
        3,
        ffmpeg_next::codec::Id::HEVC,
        "open decoder",
        ffmpeg_next::Error::InvalidData,
    );
    assert!(matches!(broken, VideoError::Decode(_)), "{broken}");
}

fn first_cluster_offset(bytes: &[u8]) -> usize {
    bytes
        .windows(4)
        .position(|window| window == [0x1f, 0x43, 0xb6, 0x75])
        .expect("the fixture has a Matroska Cluster")
}

#[test]
fn an_inspection_reports_what_the_container_states() {
    let inspection = inspect(WEBM).expect("the header reads");
    assert_eq!((inspection.width, inspection.height), (64, 64));
    assert_eq!(inspection.codec, VideoCodec::Av1);
    assert_eq!(inspection.container, VideoContainer::WebM);
    assert_eq!(
        inspection.streams, 2,
        "one picture track and one soundtrack"
    );

    let audio = inspection.audio.expect("the container carries audio");
    assert_eq!(audio.codec, VideoAudioCodec::Opus);
    assert_eq!(audio.sample_rate, 48_000);
    assert_eq!(audio.channels, 2, "the fixture's soundtrack is stereo");
}

/// What the inspection is for: reading the headers costs no codec, so the
/// numbers the importer judges are available before anything has been
/// allocated to hold a picture -- and they are available out of a file that
/// validation cannot reach the end of.
///
/// The prefix is searched rather than named. How much of a container FFmpeg
/// wants before it will state the shape is FFmpeg's business: it reads packets
/// until it is satisfied, so an offset written here would be a claim about a
/// build of FFmpeg rather than about the fixture.
#[test]
fn an_inspection_reads_the_header_where_validation_reads_every_frame() {
    let complete_frames = validate(WEBM)
        .expect("the complete fixture validates")
        .frame_count
        .expect("validation counts frames");
    let cut = (first_cluster_offset(WEBM)..WEBM.len())
        .step_by(64)
        .find(|end| inspect(&WEBM[..*end]).is_ok())
        .expect("some prefix short of the whole file states the shape");
    let headers = &WEBM[..cut];

    let inspection = inspect(headers).expect("the prefix that was just found");
    assert_eq!((inspection.width, inspection.height), (64, 64));
    assert_eq!(inspection.codec, VideoCodec::Av1);

    let frames = validate(headers).ok().and_then(|clip| clip.frame_count);
    assert!(
        frames.is_none_or(|count| count < complete_frames),
        "validation cannot find all {complete_frames} pictures in a prefix, it found {frames:?}"
    );
}

/// The two readers agree on the whole clip, which is what lets the importer ask
/// the cheap question first. They cannot be checked against each other on the
/// dimensions alone: those come from the same container field either way.
#[test]
fn an_inspection_and_a_probe_answer_alike() {
    let inspection = inspect(WEBM).expect("the header reads");
    let probed = probe(WEBM).expect("the decoder opens");

    assert_eq!(inspection.codec, probed.codec);
    assert_eq!(inspection.container, probed.container);
    assert_eq!(
        (inspection.width, inspection.height),
        (probed.width, probed.height)
    );
    assert_eq!(inspection.frame_rate, probed.frame_rate);
    assert_eq!(inspection.duration, probed.duration);
    assert_eq!(inspection.audio, probed.audio);
}

/// Derived rather than stated, so a caller cannot reach two different answers
/// about one clip by multiplying the fields itself.
#[test]
fn the_derived_numbers_are_the_stated_ones_multiplied_out() {
    let inspection = inspect(WEBM).expect("the header reads");
    assert_eq!(inspection.pixels(), 64 * 64);
    let expected =
        inspection.duration * f64::from(inspection.frame_rate) * inspection.pixels() as f64;
    assert_eq!(inspection.decode_work(), expected);
}
