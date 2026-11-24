use super::*;

use acacia_asset::{ImportProgressSink, ImportProgressUpdate};

#[derive(Default)]
struct RecordedProgress(Vec<ImportProgressUpdate>);

impl ImportProgressSink for RecordedProgress {
    fn report(&mut self, update: ImportProgressUpdate) {
        self.0.push(update);
    }
}

#[test]
fn a_video_import_reports_stages_and_monotonic_frame_progress() {
    let source_dir = make_temp_dir("progress-source");
    let cache_dir = make_temp_dir("progress-cache");
    let source_file = source_dir.join("clip.mp4");
    fs::write(&source_file, MP4_AAC).expect("write source");
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        unauthored(),
    );
    let mut progress = RecordedProgress::default();

    VideoImporter
        .execute(&ctx, &mut progress)
        .expect("fixture imports");

    assert_eq!(
        progress.0.first().map(|update| update.stage.as_str()),
        Some("probing")
    );
    assert_eq!(
        progress.0.last().map(|update| update.stage.as_str()),
        Some("publishing")
    );
    let frames: Vec<_> = progress
        .0
        .iter()
        .filter(|update| update.stage == "transcoding")
        .collect();
    assert!(
        frames.iter().any(|update| update.completed > 0),
        "the transcode reports written frames"
    );
    assert!(
        frames.iter().any(|update| update.total.is_some()),
        "the fixture's demuxer-stated frame count reaches the importer"
    );
    assert!(
        frames
            .windows(2)
            .all(|pair| pair[0].completed <= pair[1].completed)
    );
    assert!(
        frames
            .iter()
            .all(|update| update.total.is_none_or(|total| update.completed <= total))
    );

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
