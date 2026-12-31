use super::*;
use serde_json::json;

#[test]
fn measure_options_defaults_and_validation() {
    let options = MeasureOptions::default();
    assert_eq!(options.warmup_frames, 10);
    assert_eq!(options.sample_frames, 60);
    options.validate().unwrap();

    let zero = MeasureOptions {
        warmup_frames: 0,
        sample_frames: 0,
    };
    assert_eq!(zero.validate(), Err(MeasureOptionsError::ZeroSampleFrames));

    assert!(serde_json::from_value::<MeasureOptions>(json!({"unknown_field": 1})).is_err());
}

#[test]
fn measure_budget_validation_and_exact_failure_diagnostics() {
    for bad in [f64::NAN, f64::INFINITY, -0.5] {
        let budget = MeasureBudget {
            max_median_frame_ms: Some(bad),
            ..Default::default()
        };
        assert!(matches!(
            budget.validate(),
            Err(MeasureBudgetError::InvalidFrameLimit {
                field: "max_median_frame_ms",
                ..
            })
        ));
        let budget = MeasureBudget {
            max_p95_frame_ms: Some(bad),
            ..Default::default()
        };
        assert!(matches!(
            budget.validate(),
            Err(MeasureBudgetError::InvalidFrameLimit {
                field: "max_p95_frame_ms",
                ..
            })
        ));
    }

    let sample = Measurement {
        name: "combat.frame".into(),
        sample_frames: 20,
        median_frame_ms: 8.5,
        p95_frame_ms: 14.2,
        min_frame_ms: 5.0,
        max_frame_ms: 16.0,
        allocations_per_frame: Some(3),
        allocated_bytes_per_frame: Some(512),
        peak_rss_growth_bytes: Some(64 * 1024 * 1024),
        managed_allocated_bytes_per_frame: Some(1024),
    };

    MeasureBudget {
        max_median_frame_ms: Some(9.0),
        max_p95_frame_ms: Some(15.0),
        max_allocations_per_frame: Some(3),
        max_allocated_bytes_per_frame: Some(512),
        max_peak_rss_growth_bytes: Some(64 * 1024 * 1024),
        max_managed_allocated_bytes_per_frame: Some(1024),
    }
    .check(&sample)
    .unwrap();

    let cases: &[(MeasureBudget, &str, &str, &str)] = &[
        (
            MeasureBudget {
                max_median_frame_ms: Some(8.0),
                ..Default::default()
            },
            "8.500",
            "8.000",
            "20 frames",
        ),
        (
            MeasureBudget {
                max_p95_frame_ms: Some(12.0),
                ..Default::default()
            },
            "14.200",
            "12.000",
            "20 frames",
        ),
        (
            MeasureBudget {
                max_allocations_per_frame: Some(2),
                ..Default::default()
            },
            "3",
            "2",
            "20 frames",
        ),
        (
            MeasureBudget {
                max_allocated_bytes_per_frame: Some(256),
                ..Default::default()
            },
            "512",
            "256",
            "20 frames",
        ),
        (
            MeasureBudget {
                max_peak_rss_growth_bytes: Some(32 * 1024 * 1024),
                ..Default::default()
            },
            "67108864",
            "33554432",
            "20 frames",
        ),
        (
            MeasureBudget {
                max_managed_allocated_bytes_per_frame: Some(512),
                ..Default::default()
            },
            "1024",
            "512",
            "20 frames",
        ),
    ];
    for (budget, measured, limit, frames) in cases {
        let failure = budget.check(&sample).unwrap_err();
        assert_eq!(failure.kind, FailureKind::Assertion);
        assert!(failure.message.contains("combat.frame"), "{}", failure.message);
        assert!(failure.message.contains(measured), "{}", failure.message);
        assert!(failure.message.contains(limit), "{}", failure.message);
        assert!(failure.message.contains(frames), "{}", failure.message);
        assert!(failure.expected().is_some());
        assert!(failure.actual().is_some());
    }
    let unmeasured = Measurement {
        name: "unmeasured.frame".into(),
        sample_frames: 10,
        median_frame_ms: 2.0,
        p95_frame_ms: 3.0,
        min_frame_ms: 1.0,
        max_frame_ms: 4.0,
        allocations_per_frame: None,
        allocated_bytes_per_frame: None,
        peak_rss_growth_bytes: None,
        managed_allocated_bytes_per_frame: None,
    };
    for (budget, field) in [
        (
            MeasureBudget {
                max_allocations_per_frame: Some(0),
                ..Default::default()
            },
            "max_allocations_per_frame",
        ),
        (
            MeasureBudget {
                max_allocated_bytes_per_frame: Some(0),
                ..Default::default()
            },
            "max_allocated_bytes_per_frame",
        ),
        (
            MeasureBudget {
                max_peak_rss_growth_bytes: Some(0),
                ..Default::default()
            },
            "max_peak_rss_growth_bytes",
        ),
        (
            MeasureBudget {
                max_managed_allocated_bytes_per_frame: Some(0),
                ..Default::default()
            },
            "max_managed_allocated_bytes_per_frame",
        ),
    ] {
        let failure = budget.check(&unmeasured).unwrap_err();
        assert_eq!(failure.kind, FailureKind::Assertion);
        assert!(failure.message.contains(field), "{}", failure.message);
        assert!(failure.message.contains("not measured"), "{}", failure.message);
        assert!(failure.message.contains("10 frames"), "{}", failure.message);
    }
}

#[test]
fn window_excludes_warmup_reads_rss_growth_and_computes_exact_summary() {
    let mut window = MeasurementWindow::new(
        "steady.loop".into(),
        MeasureOptions {
            warmup_frames: 2,
            sample_frames: 4,
        },
        Some(MeasureBudget {
            max_median_frame_ms: Some(10.0),
            max_allocations_per_frame: Some(2),
            max_peak_rss_growth_bytes: Some(2_000_000),
            ..Default::default()
        }),
        Some(SourceLocation {
            file: "tests/perf.rs".into(),
            line: 42,
        }),
        true,
    )
    .unwrap();

    // Warm-up pushed the process mark to 50 MiB; the measured window grows it by 1 MiB.
    let rss_values = [50 * 1024 * 1024, 51 * 1024 * 1024];
    let rss_reads = std::cell::Cell::new(0usize);
    let read_rss = || {
        let index = rss_reads.get();
        rss_reads.set(index + 1);
        Some(rss_values[index])
    };

    // Warm-up frames carry huge durations and allocations that must be ignored.
    assert!(window.is_warming_up());
    window.record_sample_frame(
        999.0,
        Heap::from_counts(0, 0),
        Heap::from_counts(500, 1_000_000),
        read_rss,
    );
    assert!(window.is_warming_up());
    window.record_warmup_frame();
    assert!(!window.is_warming_up());
    assert_eq!(rss_reads.get(), 0);

    // Four measured frames driven by fake clock durations: [10.0, 2.0, 6.0, 4.0]
    // Sorted: [2.0, 4.0, 6.0, 10.0] -> median = 5.0, p95 = 10.0, min = 2.0, max = 10.0.
    let fake_frames = [
        (10.0, 500, 1_000_000, 502, 1_000_128),
        (2.0, 510, 1_000_500, 512, 1_000_628),
        (6.0, 520, 1_001_000, 522, 1_001_128),
        (4.0, 530, 1_002_000, 532, 1_002_128),
    ];
    for (elapsed_ms, before_count, before_bytes, after_count, after_bytes) in fake_frames {
        window.record_window_start_rss(read_rss);
        window.record_sample_frame(
            elapsed_ms,
            Heap::from_counts(before_count, before_bytes),
            Heap::from_counts(after_count, after_bytes),
            read_rss,
        );
    }

    assert!(window.is_complete());
    assert_eq!(
        rss_reads.get(),
        2,
        "peak RSS mark must be read at window start and window end, not per frame"
    );
    window.set_managed_allocated_bytes(2048);

    let (measurement, budget_failure) = window.finish().unwrap();
    assert!(budget_failure.is_none());
    assert_eq!(measurement.name, "steady.loop");
    assert_eq!(measurement.sample_frames, 4);
    assert_eq!(measurement.min_frame_ms, 2.0);
    assert_eq!(measurement.max_frame_ms, 10.0);
    assert_eq!(measurement.median_frame_ms, 5.0);
    assert_eq!(measurement.p95_frame_ms, 10.0);
    assert_eq!(measurement.allocations_per_frame, Some(2));
    assert_eq!(measurement.allocated_bytes_per_frame, Some(128));
    assert_eq!(measurement.peak_rss_growth_bytes, Some(1024 * 1024));
    assert_eq!(measurement.managed_allocated_bytes_per_frame, Some(512));
}

#[test]
fn stray_allocation_rounds_up_so_zero_allocation_budget_catches_it() {
    let mut window = MeasurementWindow::new(
        "zero.alloc".into(),
        MeasureOptions {
            warmup_frames: 0,
            sample_frames: 10,
        },
        Some(MeasureBudget {
            max_allocations_per_frame: Some(0),
            ..Default::default()
        }),
        None,
        true,
    )
    .unwrap();
    for frame in 0..10 {
        let delta = u64::from(frame == 5);
        window.record_window_start_rss(|| Some(1024));
        window.record_sample_frame(1.0, Heap::default(), Heap::from_counts(delta, delta * 64), || {
            Some(1024)
        });
    }
    let (measurement, budget_failure) = window.finish().unwrap();
    assert_eq!(measurement.allocations_per_frame, Some(1));
    assert_eq!(measurement.allocated_bytes_per_frame, Some(7));
    let failure = budget_failure.expect("single stray allocation must breach zero budget");
    assert_eq!(failure.kind, FailureKind::Assertion);
    assert!(failure.message.contains("10 frames"), "{}", failure.message);
}

#[test]
fn parse_proc_status_prefers_vmhwm_and_falls_back_to_vmrss() {
    let with_hwm = "Name:\tworker\nVmHWM:\t   4096 kB\nVmRSS:\t   2048 kB\n";
    assert_eq!(parse_proc_status_rss_bytes(with_hwm), Some(4096 * 1024));

    let rss_only = "Name:\tworker\nVmRSS:\t   2048 kB\n";
    assert_eq!(parse_proc_status_rss_bytes(rss_only), Some(2048 * 1024));

    assert_eq!(parse_proc_status_rss_bytes("Name:\tworker\n"), None);
}
