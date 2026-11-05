use cucumber::event::Retries;

use super::{
    collector::reject_retry_metadata,
    tests::{accumulator, metadata},
};

#[test]
fn retry_metadata_invalidates_the_run_instead_of_accepting_a_later_attempt() {
    let mut accumulator = accumulator(metadata("runtime-retry-control-001"));

    assert!(reject_retry_metadata(
        &mut accumulator,
        Some(Retries {
            current: 0,
            left: 1,
        }),
    ));
    assert!(reject_retry_metadata(
        &mut accumulator,
        Some(Retries {
            current: 1,
            left: 0,
        }),
    ));
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert!(!report.is_success());
    assert_eq!(report.run_failures().len(), 2);
    assert!(
        report
            .run_failures()
            .iter()
            .all(|failure| failure.code().as_str() == "cucumber.retry.forbidden")
    );
    assert!(
        report
            .run_failures()
            .iter()
            .any(|failure| failure.diagnostic().contains("current=0, left=1"))
    );
    assert!(
        report
            .run_failures()
            .iter()
            .any(|failure| failure.diagnostic().contains("current=1, left=0"))
    );
}
