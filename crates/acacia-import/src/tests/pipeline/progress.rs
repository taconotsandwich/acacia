use acacia_asset::{ImportProgressSink, ImportProgressUpdate};
use acacia_core::AssetId;

use super::{ImportBatchAction, ImportBatchCancellation, ImportBatchProgress, ImportBatchProgressReporter};

#[test]
fn action_progress_sink_forwards_updates_and_tracks_cancellation() {
    let cancellation = ImportBatchCancellation::new();
    let mut events = Vec::new();
    let action = ImportBatchAction {
        index: 0,
        asset_id: AssetId::new(),
        importer_id: "copy".to_owned(),
        source_path: "assets/item.txt".to_owned(),
    };
    let update = ImportProgressUpdate::new("copying", 1, Some(2)).expect("valid progress update");

    {
        let mut on_event = |event| events.push(event);
        let mut reporter = ImportBatchProgressReporter::new(&cancellation, &mut on_event);
        let mut sink = reporter.action_sink(&action);
        assert!(
            !sink.is_cancelled(),
            "action sink must reflect an active cancellation token before cancel"
        );
        sink.report(update.clone());
        cancellation.cancel();
        assert!(
            sink.is_cancelled(),
            "action sink must reflect cancellation after the token is cancelled"
        );
    }

    assert_eq!(events, vec![ImportBatchProgress::ActionAdvanced { action, update }]);
}
