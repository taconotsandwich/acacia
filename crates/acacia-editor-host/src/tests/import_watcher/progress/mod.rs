use super::*;

#[test]
fn publishing_progress_stays_below_terminal_progress() {
    let job_id = EditorJobId::from_u64(1);
    let publishing = import_progress_update(job_id, ImportBatchProgress::Publishing { completed: 4, total: 4 }, 75);
    assert_eq!(publishing.progress_percent, 99);

    let published = import_progress_update(
        job_id,
        ImportBatchProgress::Published {
            completed: 4,
            total: 4,
            generation_sha256: acacia_asset::hash_bytes(b"generation"),
        },
        publishing.progress_percent,
    );
    assert_eq!(published.progress_percent, 100);
}

#[test]
fn empty_batch_progress_does_not_divide_or_finish_before_publication() {
    let progress = import_progress_update(
        EditorJobId::from_u64(2),
        ImportBatchProgress::Publishing { completed: 0, total: 0 },
        0,
    );
    assert_eq!(progress.progress_percent, 0);
}

#[test]
fn retrying_progress_restarts_the_batch_and_names_the_cleared_sources() {
    let progress = import_progress_update(
        EditorJobId::from_u64(3),
        ImportBatchProgress::Retrying {
            source_paths: vec!["assets/leaf.fmt".to_string(), "assets/root.fmt".to_string()],
        },
        60,
    );
    assert_eq!(progress.progress_percent, 0);
    assert_eq!(
        progress.message,
        "Cleared the import cache of 2 source(s) after a stale entry failed; importing again."
    );
}
