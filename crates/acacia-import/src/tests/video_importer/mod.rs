use super::*;
use acacia_core::AssetId;
use acacia_video::{VideoCodec, VideoContainer};

const WEBM: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/tiny_av1_opus.webm");

fn make_temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("acacia-video-import-{tag}-{}", AssetId::new()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn metadata_claims_compressed_video_containers() {
    assert_eq!(VideoImporter.metadata().algorithm_version, "v2");
    assert_eq!(
        VideoImporter.metadata().extensions,
        acacia_video::IMPORTABLE_VIDEO_EXTENSIONS
    );
}

#[test]
fn import_preserves_compressed_container() {
    let source_dir = make_temp_dir("source");
    let cache_dir = make_temp_dir("cache");
    let source_file = source_dir.join("clip.webm");
    fs::write(&source_file, WEBM).expect("write source");

    let ctx = crate::test_support::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = VideoImporter.execute(&ctx).expect("import succeeds");
    assert_eq!(result.outputs[0].type_name, "acacia.video.videoclip");

    let cached = fs::read(&result.outputs[0].output_path).expect("read cached video");
    assert_eq!(cached, WEBM);
    let clip = acacia_video::VideoClip::from_bytes(&cached).expect("cached video loads");
    assert_eq!(clip.codec, VideoCodec::Av1);
    assert_eq!(clip.container, VideoContainer::WebM);

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn import_rejects_empty_file() {
    let source_dir = make_temp_dir("empty-source");
    let cache_dir = make_temp_dir("empty-cache");
    let source_file = source_dir.join("empty.avi");
    fs::write(&source_file, b"").expect("write source");

    let ctx = crate::test_support::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    assert!(VideoImporter.execute(&ctx).is_err());

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
