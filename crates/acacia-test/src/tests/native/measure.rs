use super::*;
use crate::TestCommand;

#[test]
fn measure_frames_enqueues_begin_measure_and_returns_total_wait_frames() {
    let mut context = TestContext::default();
    let options = MeasureOptions {
        warmup_frames: 3,
        sample_frames: 12,
    };
    let budget = MeasureBudget {
        max_allocations_per_frame: Some(4),
        ..Default::default()
    };
    let step = Measure::frames(&mut context, "physics.step", options, Some(budget)).unwrap();
    assert_eq!(step, TestStep::WaitFrames(15));
    let commands = context.drain_commands();
    assert_eq!(commands.len(), 1);
    match &commands[0] {
        TestCommand::BeginMeasure {
            name,
            options: recorded_options,
            budget: recorded_budget,
            source,
        } => {
            assert_eq!(name, "physics.step");
            assert_eq!(*recorded_options, options);
            assert_eq!(*recorded_budget, Some(budget));
            assert_eq!(source.as_ref().unwrap().file, file!());
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[test]
fn measure_frames_rejects_invalid_arguments_without_enqueuing() {
    let mut context = TestContext::default();
    assert!(Measure::frames(&mut context, "  ", MeasureOptions::default(), None).is_err());
    assert!(
        Measure::frames(
            &mut context,
            "zero",
            MeasureOptions {
                warmup_frames: 1,
                sample_frames: 0,
            },
            None,
        )
        .is_err()
    );
    assert!(
        Measure::frames(
            &mut context,
            "bad-budget",
            MeasureOptions::default(),
            Some(MeasureBudget {
                max_median_frame_ms: Some(-1.0),
                ..Default::default()
            }),
        )
        .is_err()
    );
    assert!(context.drain_commands().is_empty());
}

#[test]
fn measure_run_with_fake_clock_and_counters_reads_rss_once() {
    let fake_durations = [5.0, 1.0, 3.0, 7.0, 9.0];
    let mut duration_index = 0usize;
    let mut alloc_step = 0u64;
    let mut rss_reads = 0u32;
    let mut ran = 0u32;
    let measurement = run_with(
        "inline.work".into(),
        5,
        || ran += 1,
        || {
            let ms = fake_durations[duration_index];
            duration_index += 1;
            move || ms
        },
        || {
            let current = AllocationSnapshot {
                allocations: alloc_step,
                allocated_bytes: alloc_step * 64,
                ..Default::default()
            };
            alloc_step += 1;
            current
        },
        || {
            rss_reads += 1;
            8_388_608
        },
    )
    .unwrap();
    assert_eq!(ran, 5);
    assert_eq!(rss_reads, 1);
    assert_eq!(measurement.name, "inline.work");
    assert_eq!(measurement.sample_frames, 5);
    assert_eq!(measurement.min_frame_ms, 1.0);
    assert_eq!(measurement.median_frame_ms, 5.0);
    assert_eq!(measurement.p95_frame_ms, 9.0);
    assert_eq!(measurement.max_frame_ms, 9.0);
    assert_eq!(measurement.allocations_per_frame, 1);
    assert_eq!(measurement.allocated_bytes_per_frame, 64);
    assert_eq!(measurement.peak_rss_bytes, 8_388_608);
    assert_eq!(measurement.managed_allocated_bytes_per_frame, None);

    assert!(Measure::run("", 1, || {}).is_err());
    assert!(Measure::run("zero", 0, || {}).is_err());
}
