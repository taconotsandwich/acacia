use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_audio::{Audio, AudioClock, AudioPlugin, engine::AudioState};
use acacia_video::{AudioRoute, PlaybackSession, VideoClip, VideoReadiness};

use super::*;

const SURROUND: &[u8] = include_bytes!("../../../../acacia-video/src/decode/fixtures/surround_5_1_audio.webm");
const MONO: &[u8] = include_bytes!("../../../../acacia-video/src/decode/fixtures/mono_audio.webm");
const SILENT: &[u8] = include_bytes!("../../../../acacia-video/src/decode/fixtures/silent.webm");

#[test]
fn import_modes_publish_only_playable_soundtrack_layouts() {
    for (name, bytes, channels) in [
        ("surround", SURROUND, Some(6)),
        ("mono", MONO, Some(1)),
        ("stereo", WEBM, Some(2)),
        ("silent", SILENT, None),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join(format!("{name}.webm"));
        fs::write(&source, bytes).unwrap();
        assert_eq!(
            acacia_video_ffmpeg::inspect_path(&source)
                .unwrap()
                .audio
                .map(|audio| audio.channels),
            channels
        );
        for mode in [
            VideoImportMode::Auto,
            VideoImportMode::Preserve,
            VideoImportMode::Transcode,
        ] {
            let request = acacia_import_test_support::requests::execute_request(
                AssetId::new(),
                source.to_string_lossy().into_owned(),
                directory.path().to_string_lossy().into_owned(),
                authored(&VideoImportSettings {
                    mode,
                    ..Default::default()
                }),
            );
            let (output, temporary) = artifact_paths(&request);
            let result = VideoImporter.execute(&request, &mut ());
            if channels == Some(6) && mode == VideoImportMode::Preserve {
                let error = result.expect_err("strict preserve refuses surround Opus").to_string();
                assert!(error.contains("6 channels"), "{error}");
                assert!(!output.exists());
                assert!(!temporary.exists());
                continue;
            }
            result.unwrap_or_else(|error| panic!("{name} {mode:?}: {error}"));
            let clip = acacia_video::engine::video_clip_from_bytes(&fs::read(output).unwrap()).unwrap();
            assert_eq!(
                acacia_video::engine::video_clip_audio(&clip).is_some(),
                channels.is_some()
            );
            assert!(acacia_video::engine::video_clip_audio(&clip).is_none_or(|audio| matches!(audio.channels, 1 | 2)));
            assert_streams(clip, channels.is_some());
        }
    }
}

fn assert_streams(clip: VideoClip, has_audio: bool) {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    let handle = acacia_loader::Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip));
    let mut session = PlaybackSession::new(
        handle,
        "imported.webm".into(),
        Arc::new(acacia_video::decode::budget::DecodeBudget::for_host()),
    );
    session.play();
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let clock = app.world.resource::<AudioClock>();
    let route = Some(AudioRoute {
        state: Some(&state),
        clock: Some(&clock),
        voice: 1,
        settings: Default::default(),
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut audible = false;
    loop {
        let update = session.tick(0.0, route);
        assert_ne!(update.readiness, VideoReadiness::Failed, "{:?}", session.last_error());
        let pcm = state.render(256).unwrap();
        assert!(pcm.iter().all(|sample| sample.is_finite()));
        audible |= pcm.iter().any(|sample| sample.abs() > 0.0001);
        if session.presented().is_some() && (!has_audio || audible) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "picture or streaming soundtrack never arrived"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    session.stop();
    session.tick(0.0, route);
    state.render(256).unwrap();
    drop(session);
}

#[test]
fn preserved_metadata_respects_the_runtime_boundary_before_publication() {
    for size in [65_535, 65_536, 65_537, 100 * 1024] {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("tagged.webm");
        fs::write(&source, with_tag_payload(WEBM, size)).unwrap();
        let inspection = acacia_video_ffmpeg::inspect_path(&source).unwrap();
        assert!(inspection.metadata_bytes < 1024 * 1024);
        for mode in [VideoImportMode::Preserve, VideoImportMode::Auto] {
            let request = acacia_import_test_support::requests::execute_request(
                AssetId::new(),
                source.to_string_lossy().into_owned(),
                directory.path().to_string_lossy().into_owned(),
                authored(&VideoImportSettings {
                    mode,
                    ..Default::default()
                }),
            );
            let (output, temporary) = artifact_paths(&request);
            let result = VideoImporter.execute(&request, &mut ());
            if size > 65_536 && mode == VideoImportMode::Preserve {
                let error = result.expect_err("runtime refuses oversized Tags").to_string();
                assert!(error.contains("metadata") && error.contains("65536"), "{error}");
                assert!(!output.exists());
                assert!(!temporary.exists());
            } else {
                result.unwrap_or_else(|error| panic!("Tags {size} {mode:?}: {error}"));
                let clip = acacia_video::engine::video_clip_from_bytes(&fs::read(output).unwrap()).unwrap();
                assert!(acacia_video::engine::video_clip_poster_frame(&clip).is_some());
            }
        }
    }
}

fn element(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut result = id.to_vec();
    result.extend_from_slice(&((1_u64 << 56) | payload.len() as u64).to_be_bytes());
    result.extend_from_slice(payload);
    result
}

fn tags(comment: &[u8]) -> Vec<u8> {
    let mut simple = element(&[0x45, 0xa3], b"COMMENT");
    simple.extend(element(&[0x44, 0x87], comment));
    element(&[0x73, 0x73], &element(&[0x67, 0xc8], &simple))
}

fn with_tag_payload(source: &[u8], size: usize) -> Vec<u8> {
    let tags = tags(&vec![b'x'; size - tags(b"").len()]);
    assert_eq!(tags.len(), size);
    let (_, ebml_data, ebml_end) = read_element(source, 0);
    assert!(ebml_data < ebml_end);
    let (_, segment_data, segment_end) = read_element(source, ebml_end);
    let mut payload = element(&[0x12, 0x54, 0xc3, 0x67], &tags);
    let mut cursor = segment_data;
    while cursor < segment_end {
        let (id, _, end) = read_element(source, cursor);
        // Remove old tags and absolute seek offsets; sequential media is intact.
        if !matches!(id, 0x1254_c367 | 0x114d_9b74 | 0x1c53_bb6b) {
            payload.extend_from_slice(&source[cursor..end]);
        }
        cursor = end;
    }
    let mut output = source[..ebml_end].to_vec();
    output.extend(element(&[0x18, 0x53, 0x80, 0x67], &payload));
    output
}

fn read_element(bytes: &[u8], offset: usize) -> (u64, usize, usize) {
    let id_width = bytes[offset].leading_zeros() as usize + 1;
    let id = bytes[offset..offset + id_width]
        .iter()
        .fold(0, |n, byte| (n << 8) | u64::from(*byte));
    let size_at = offset + id_width;
    let size_width = bytes[size_at].leading_zeros() as usize + 1;
    let mut size = u64::from(bytes[size_at]) & (0xff_u64 >> size_width);
    for byte in &bytes[size_at + 1..size_at + size_width] {
        size = (size << 8) | u64::from(*byte);
    }
    let data = size_at + size_width;
    (id, data, data + size as usize)
}
