use super::*;

use crate::test_helpers::backend::Fixture;
use acacia_rhi::{Fact, RhiError};

#[test]
fn completed_readback_preserves_query_range_submission_and_counter_width() {
    let fixture = Fixture::new();
    let pool = TimestampQueryPool::new(&fixture.gpu, 3).unwrap();
    let submission = fixture.submit(&pool, 4);
    let writes = fixture.raw.writes(submission);
    assert_eq!(writes.iter().map(|(_, index)| *index).collect::<Vec<_>>(), [0, 1, 2, 3]);
    assert_eq!(fixture.raw.state().queries[0].1.count, 6);
    fixture.raw.respond(submission, Ok(None));
    let expected = TimestampResults {
        values: vec![250, 5, 8, 30],
        valid_bits: Some(8),
    };
    fixture.raw.respond(submission, Ok(Some(expected.clone())));

    assert!(pool.read_completed(&fixture.gpu, 4, submission).unwrap().is_none());
    assert_eq!(
        pool.read_completed(&fixture.gpu, 4, submission).unwrap(),
        Some(expected)
    );
    assert_eq!(
        fixture.raw.state().reads,
        vec![
            TimestampReadback {
                query_set: writes[0].0,
                range: 0..4,
                after: submission,
            };
            2
        ]
    );
    assert!(fixture.raw.state().destroyed.is_empty());
    fixture.assert_no_blocking_calls();
    drop(pool);
    assert_eq!(fixture.raw.state().destroyed, [writes[0].0]);
}

#[test]
fn invalid_result_counts_never_reach_the_backend() {
    let fixture = Fixture::new();
    let pool = TimestampQueryPool::new(&fixture.gpu, 2).unwrap();
    let submission = fixture.submit(&pool, 2);
    for count in [0, 5, u32::MAX] {
        assert!(matches!(
            pool.read_completed(&fixture.gpu, count, submission),
            Err(GpuError::Command(_))
        ));
    }
    assert!(fixture.raw.state().reads.is_empty());
    fixture.assert_no_blocking_calls();
}

#[test]
fn unavailable_features_period_or_capacity_do_not_allocate_queries() {
    for (features, period) in [
        (GraphicsFeatures::TIMESTAMP_QUERY, Fact::exact(1_000)),
        (GraphicsFeatures::empty(), Fact::exact(1_000)),
        (GraphicsFeatures::all(), Fact::unavailable()),
        (GraphicsFeatures::all(), Fact::exact(0)),
    ] {
        let fixture = Fixture::with_capabilities(features, period);
        assert!(TimestampQueryPool::new(&fixture.gpu, 1).is_none());
        assert!(fixture.raw.state().queries.is_empty());
    }
    let fixture = Fixture::new();
    assert!(TimestampQueryPool::new(&fixture.gpu, 0).is_none());
    assert!(TimestampQueryPool::new(&fixture.gpu, u32::MAX).is_none());
    assert!(fixture.raw.state().queries.is_empty());
    assert_eq!(TimestampQueryPool::timestamp_period_ns(&fixture.gpu), Some(2.0));
}

#[test]
fn timestamp_device_loss_propagates_and_marks_all_gpu_device_clones() {
    let fixture = Fixture::new();
    let gpu_clone = fixture.gpu.clone();
    let pool = TimestampQueryPool::new(&fixture.gpu, 1).unwrap();
    let submission = fixture.submit(&pool, 2);
    fixture.raw.respond(
        submission,
        Err(RhiError::DeviceLost {
            reason: "injected timestamp loss".into(),
        }),
    );
    assert!(matches!(pool.read_completed(&fixture.gpu, 2, submission),
        Err(GpuError::Rhi(RhiError::DeviceLost { reason })) if reason == "injected timestamp loss"));
    assert!(fixture.gpu.is_device_lost());
    assert!(gpu_clone.is_device_lost());
    fixture.assert_no_blocking_calls();
}

#[test]
fn timestamp_backend_errors_are_errors_not_pending_results() {
    let fixture = Fixture::new();
    let pool = TimestampQueryPool::new(&fixture.gpu, 1).unwrap();
    let submission = fixture.submit(&pool, 2);
    fixture.raw.respond(
        submission,
        Err(RhiError::Unsupported {
            operation: "timestamp readback",
        }),
    );
    assert!(matches!(
        pool.read_completed(&fixture.gpu, 2, submission),
        Err(GpuError::Rhi(RhiError::Unsupported {
            operation: "timestamp readback"
        }))
    ));
    assert!(!fixture.gpu.is_device_lost());
    fixture.assert_no_blocking_calls();
}

#[test]
fn read_completed_query_limit_is_twice_pool_capacity() {
    let fixture = Fixture::new();
    let small_pool = TimestampQueryPool::new(&fixture.gpu, 1).unwrap();
    let small_submission = fixture.submit(&small_pool, 2);
    assert!(matches!(
        small_pool.read_completed(&fixture.gpu, 3, small_submission),
        Err(GpuError::Command(_))
    ));
    assert!(fixture.raw.state().reads.is_empty());

    let odd_pool = TimestampQueryPool::new(&fixture.gpu, 3).unwrap();
    let odd_submission = fixture.submit(&odd_pool, 6);
    let expected = TimestampResults {
        values: vec![10, 20, 30, 40, 50, 60],
        valid_bits: Some(64),
    };
    fixture.raw.respond(odd_submission, Ok(Some(expected.clone())));
    assert_eq!(
        odd_pool.read_completed(&fixture.gpu, 6, odd_submission).unwrap(),
        Some(expected)
    );
    fixture.assert_no_blocking_calls();
}
