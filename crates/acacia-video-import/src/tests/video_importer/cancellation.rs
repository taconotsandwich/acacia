use super::*;

struct CancelAfterFirstFrame {
    cancelled: bool,
}

impl ImportProgressSink for CancelAfterFirstFrame {
    fn report(&mut self, update: ImportProgressUpdate) {
        if update.stage == "transcoding" && update.completed > 0 {
            self.cancelled = true;
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

#[test]
fn a_cancelled_video_import_leaves_no_destination_or_temporary_sibling() {
    let source_dir = make_temp_dir("cancelled-source");
    let cache_dir = make_temp_dir("cancelled-cache");
    let source_file = source_dir.join("clip.webm");
    fs::write(&source_file, WEBM).expect("write source");

    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Transcode,
        keep_audio: false,
        max_import_seconds: 0.0,
        ..VideoImportSettings::default()
    });
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings,
    );
    let (output, temporary) = artifact_paths(&ctx);
    let mut progress = CancelAfterFirstFrame { cancelled: false };

    VideoImporter
        .execute(&ctx, &mut progress)
        .expect_err("cancellation interrupts the transcode");

    assert!(!output.exists(), "no destination artifact was published");
    assert!(
        !temporary.exists(),
        "the pending output removed its temporary sibling"
    );

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
