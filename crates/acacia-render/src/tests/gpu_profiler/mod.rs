use super::*;
use acacia_rhi::{QuerySetHandle, RhiError, TimestampResults};

use crate::timestamp_test_support::Fixture;

fn setup(capacity: u32, frames_in_flight: usize) -> (Fixture, GpuProfiler) {
    let fixture = Fixture::new();
    let profiler = GpuProfiler::with_limits(&fixture.gpu, capacity, frames_in_flight).unwrap();
    fixture.assert_no_blocking_calls();
    (fixture, profiler)
}

fn record(
    fixture: &Fixture,
    profiler: &mut GpuProfiler,
    frame: Option<u64>,
    labels: &[&str],
) -> (SubmissionId, QuerySetHandle) {
    let frame = profiler.begin_frame(frame).expect("a free profiling slot");
    let submission = fixture.submit(frame.pool(), labels.len() as u32 * 2);
    let writes = fixture.raw.writes(submission);
    let query = writes[0].0;
    assert!(writes.iter().all(|(handle, _)| *handle == query));
    assert_eq!(
        writes.iter().map(|(_, index)| *index).collect::<Vec<_>>(),
        (0..labels.len() as u32 * 2).collect::<Vec<_>>()
    );
    profiler.submitted(Some(submission), labels.iter().map(|label| (*label).into()).collect());
    (submission, query)
}

fn ready(fixture: &Fixture, submission: SubmissionId, values: &[u64]) {
    fixture.raw.respond(
        submission,
        Ok(Some(TimestampResults {
            values: values.into(),
            valid_bits: None,
        })),
    );
}

#[test]
fn full_ring_retains_pending_queries_and_skips_without_waiting_or_reallocation() {
    let (fixture, mut profiler) = setup(2, 2);
    let (first, first_query) = record(&fixture, &mut profiler, Some(40), &["shadow", "lighting"]);
    let (second, second_query) = record(&fixture, &mut profiler, Some(77), &["post"]);
    assert_ne!(first_query, second_query);
    let allocated = fixture.raw.state().queries.len();
    let destroyed = fixture.raw.state().destroyed.clone();

    // Even a ready later submission cannot release the oldest pending slot.
    ready(&fixture, second, &[300, 450]);
    for frame_number in [91, 99, 101] {
        assert!(profiler.resolve(&fixture.gpu).unwrap().is_empty());
        assert!(profiler.begin_frame(Some(frame_number)).is_none());
        assert_eq!(profiler.pending.len(), 2);
        assert!(profiler.free.is_empty());
        assert!(profiler.recording.is_none());
    }
    assert_eq!(profiler.dropped_frames(), 3);
    let state = fixture.raw.state();
    assert_eq!(state.queries.len(), allocated);
    assert_eq!(state.destroyed, destroyed);
    assert_eq!(state.reads.len(), 3);
    assert!(
        state
            .reads
            .iter()
            .all(|read| read.query_set == first_query && read.after == first && read.range == (0..4))
    );
    drop(state);

    ready(&fixture, first, &[100, 160, 170, 230]);
    let completed = profiler.resolve(&fixture.gpu).unwrap();
    assert_eq!(
        completed.iter().map(|frame| frame.frame_number).collect::<Vec<_>>(),
        [40, 77]
    );
    assert_eq!(
        completed[0]
            .passes
            .iter()
            .map(|pass| pass.name.as_str())
            .collect::<Vec<_>>(),
        ["shadow", "lighting"]
    );
    assert_eq!(completed[0].passes[0].duration_us, 0.12);
    assert_eq!(completed[0].passes[1].duration_us, 0.12);
    assert_eq!(completed[1].passes[0].name, "post");
    assert_eq!(completed[1].passes[0].duration_us, 0.3);
    assert!(profiler.pending.is_empty());
    assert_eq!(profiler.free.len(), 2);
    let (_, reused) = record(&fixture, &mut profiler, Some(150), &["recycled"]);
    assert!([first_query, second_query].contains(&reused));
    assert_eq!(fixture.raw.state().queries.len(), allocated);
    fixture.assert_no_blocking_calls();
}

#[test]
fn consuming_one_frame_recycles_only_its_slot_while_later_frame_stays_pending() {
    let (fixture, mut profiler) = setup(1, 2);
    let (first, first_query) = record(&fixture, &mut profiler, Some(100), &["first"]);
    let (second, second_query) = record(&fixture, &mut profiler, Some(200), &["second"]);
    ready(&fixture, first, &[10, 20]);
    let completed = profiler.resolve(&fixture.gpu).unwrap();
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].frame_number, 100);
    assert_eq!(profiler.pending.len(), 1);
    assert_eq!(profiler.pending[0].submission, second);
    assert_eq!(profiler.free.len(), 1);

    let (third, third_query) = record(&fixture, &mut profiler, Some(300), &["third"]);
    assert_eq!(third_query, first_query);
    assert_ne!(third_query, second_query);
    assert_eq!(profiler.pending.len(), 2);
    assert!(profiler.begin_frame(Some(301)).is_none());
    ready(&fixture, second, &[30, 50]);
    ready(&fixture, third, &[60, 90]);
    let completed = profiler.resolve(&fixture.gpu).unwrap();
    assert_eq!(
        completed.iter().map(|frame| frame.frame_number).collect::<Vec<_>>(),
        [200, 300]
    );
    let reads = fixture.raw.state().reads.clone();
    assert_eq!(
        reads.iter().map(|r| (r.query_set, r.after)).collect::<Vec<_>>(),
        [
            (first_query, first),
            (second_query, second),
            (second_query, second),
            (first_query, third)
        ]
    );
    assert!(reads.iter().all(|read| read.range == (0..2)));
    fixture.assert_no_blocking_calls();
}

#[test]
fn fallback_frame_ids_advance_past_explicit_and_dropped_frames() {
    let (fixture, mut profiler) = setup(1, 1);
    let (first, _) = record(&fixture, &mut profiler, Some(500), &["explicit"]);
    assert!(profiler.begin_frame(None).is_none()); // Frame 501 is dropped.
    ready(&fixture, first, &[10, 20]);
    assert_eq!(profiler.resolve(&fixture.gpu).unwrap()[0].frame_number, 500);
    let (next, _) = record(&fixture, &mut profiler, None, &["fallback"]);
    ready(&fixture, next, &[30, 40]);
    assert_eq!(profiler.resolve(&fixture.gpu).unwrap()[0].frame_number, 502);
    assert_eq!(profiler.dropped_frames(), 1);
    fixture.assert_no_blocking_calls();
}

#[test]
fn cancelled_failed_and_empty_frames_release_exactly_one_slot_without_readback() {
    let (fixture, mut profiler) = setup(1, 1);
    assert!(profiler.begin_frame(Some(1)).is_some());
    profiler.cancel_frame();
    profiler.cancel_frame();
    assert_eq!(profiler.free.len(), 1);

    assert!(profiler.begin_frame(Some(2)).is_some());
    profiler.submitted(None, vec!["failed submit".into()]);
    assert_eq!(profiler.free.len(), 1);
    let frame = profiler.begin_frame(Some(3)).unwrap();
    let submission = fixture.submit(frame.pool(), 0);
    profiler.submitted(Some(submission), Vec::new());
    assert_eq!(profiler.free.len(), 1);
    assert!(profiler.pending.is_empty());
    assert!(profiler.resolve(&fixture.gpu).unwrap().is_empty());
    assert!(fixture.raw.state().reads.is_empty());

    let (submission, _) = record(&fixture, &mut profiler, Some(4), &["valid"]);
    ready(&fixture, submission, &[10, 20]);
    assert_eq!(profiler.resolve(&fixture.gpu).unwrap()[0].frame_number, 4);
    assert_eq!(profiler.free.len(), 1);
    assert_eq!(profiler.dropped_frames(), 0);
    fixture.assert_no_blocking_calls();
}

#[test]
fn malformed_completed_samples_are_dropped_and_the_consumed_slot_is_recycled() {
    let (fixture, mut profiler) = setup(1, 1);
    let (short, query) = record(&fixture, &mut profiler, Some(10), &["short"]);
    ready(&fixture, short, &[10]);
    assert!(profiler.resolve(&fixture.gpu).unwrap().is_empty());
    assert_eq!(profiler.dropped_frames(), 1);
    assert!(profiler.pending.is_empty());

    let (backwards, reused) = record(&fixture, &mut profiler, Some(11), &["backwards"]);
    assert_eq!(query, reused);
    ready(&fixture, backwards, &[100, 50]);
    assert!(profiler.resolve(&fixture.gpu).unwrap().is_empty());
    assert_eq!(profiler.dropped_frames(), 2);
    let (valid, reused) = record(&fixture, &mut profiler, Some(12), &["valid"]);
    assert_eq!(query, reused);
    ready(&fixture, valid, &[100, 150]);
    let completed = profiler.resolve(&fixture.gpu).unwrap();
    assert_eq!(completed[0].frame_number, 12);
    assert_eq!(completed[0].passes[0].duration_us, 0.1);
    fixture.assert_no_blocking_calls();
}

#[test]
fn backend_read_errors_stop_instrumentation_and_device_loss_still_propagates() {
    for kind in ["unsupported", "backend", "lost"] {
        let (fixture, mut profiler) = setup(1, 2);
        let (submission, query) = record(&fixture, &mut profiler, Some(42), &["failure"]);
        let error = match kind {
            "unsupported" => RhiError::Unsupported {
                operation: "timestamp readback",
            },
            "backend" => RhiError::Backend {
                backend: fixture.gpu.backend().id,
                code: "timestamp-query".into(),
                message: "injected failure".into(),
            },
            "lost" => RhiError::DeviceLost {
                reason: "injected timestamp loss".into(),
            },
            _ => unreachable!(),
        };
        fixture.raw.respond(submission, Err(error));
        match (kind, profiler.resolve(&fixture.gpu)) {
            ("unsupported", Err(GpuError::Rhi(RhiError::Unsupported { operation }))) => {
                assert_eq!(operation, "timestamp readback")
            }
            ("backend", Err(GpuError::Rhi(RhiError::Backend { code, .. }))) => {
                assert_eq!(code, "timestamp-query")
            }
            ("lost", Err(GpuError::Rhi(RhiError::DeviceLost { reason }))) => {
                assert_eq!(reason, "injected timestamp loss")
            }
            (_, result) => panic!("read error changed meaning: {kind}: {result:?}"),
        }
        assert_eq!(fixture.gpu.is_device_lost(), kind == "lost");
        assert!(profiler.disabled);
        assert!(
            profiler.begin_frame(Some(43)).is_none(),
            "a free slot must not restart failed instrumentation"
        );
        assert!(profiler.resolve(&fixture.gpu).unwrap().is_empty());
        assert_eq!(
            fixture.raw.state().reads.len(),
            1,
            "disabled collectors must not retry readback"
        );
        assert!(
            !fixture.raw.state().destroyed.contains(&query),
            "unconsumed pending storage must remain alive"
        );
        fixture.assert_no_blocking_calls();
        drop(profiler);
        assert!(fixture.raw.state().destroyed.contains(&query));
    }
}

#[test]
fn zero_in_flight_limit_allocates_no_timestamp_storage() {
    let fixture = Fixture::new();
    assert!(GpuProfiler::with_limits(&fixture.gpu, 1, 0).is_none());
    assert!(fixture.raw.state().queries.is_empty());
    fixture.assert_no_blocking_calls();
}

#[test]
fn configured_setup_is_opt_in_and_preserves_pending_frames_across_toggles() {
    let fixture = Fixture::new();
    let mut world = acacia_ecs::World::new();
    prepare_gpu_profiler(&mut world, &fixture.gpu, false);
    assert!(world.get_resource::<GpuProfiler>().is_none());
    assert!(fixture.raw.state().queries.is_empty());

    prepare_gpu_profiler(&mut world, &fixture.gpu, true);
    let allocated = fixture.raw.state().queries.len();
    let mut profiler = world.resource_mut::<GpuProfiler>();
    let (submission, _) = record(&fixture, &mut profiler, Some(42), &["pending"]);
    for enabled in [false, true, true] {
        prepare_gpu_profiler(&mut world, &fixture.gpu, enabled);
        assert_eq!(fixture.raw.state().queries.len(), allocated);
    }
    ready(&fixture, submission, &[10, 20]);
    let completed = world.resource_mut::<GpuProfiler>().resolve(&fixture.gpu).unwrap();
    assert_eq!(completed[0].frame_number, 42);
    fixture.assert_no_blocking_calls();
}

#[test]
fn configured_setup_preserves_a_manually_inserted_collector() {
    let (fixture, profiler) = setup(7, 1);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(profiler);
    let allocated = fixture.raw.state().queries.len();
    prepare_gpu_profiler(&mut world, &fixture.gpu, true);
    let mut profiler = world.resource_mut::<GpuProfiler>();
    assert_eq!(profiler.begin_frame(Some(1)).unwrap().pool().capacity(), 7);
    assert_eq!(fixture.raw.state().queries.len(), allocated);
    fixture.assert_no_blocking_calls();
}

#[test]
fn default_collector_holds_multiple_submissions_per_frame_without_dropping() {
    let fixture = Fixture::new();
    let mut profiler = GpuProfiler::new(&fixture.gpu).expect("default GPU profiler");
    let mut pending = Vec::new();
    for frame_number in 0..3_u64 {
        for pass in ["vfx_gpu_simulate", "water_cascades", "gbuffer"] {
            let (submission, _) = record(&fixture, &mut profiler, Some(frame_number), &[pass]);
            pending.push(submission);
        }
    }
    assert_eq!(
        profiler.dropped_frames(),
        0,
        "three multi-submission frames in flight must fit without drops"
    );
    for (index, submission) in pending.into_iter().enumerate() {
        let start = (index as u64 + 1) * 100;
        ready(&fixture, submission, &[start, start + 50]);
    }
    let completed = profiler.resolve(&fixture.gpu).unwrap();
    assert_eq!(completed.len(), 9);
    assert_eq!(profiler.dropped_frames(), 0);
    fixture.assert_no_blocking_calls();
}

#[test]
fn profile_gpu_submission_records_encoder_passes_and_merges_same_frame() {
    use acacia_gpu::api::CommandEncoderDescriptor;

    let fixture = Fixture::new();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(GpuProfiler::new(&fixture.gpu).unwrap());
    world.insert_resource(acacia_app::PendingGpuPassTimings(Vec::new()));

    let first = crate::engine::profile_gpu_submission(&mut world, &fixture.gpu, |recorder| {
        let mut encoder = fixture
            .gpu
            .create_command_encoder(&CommandEncoderDescriptor { label: Some("vfx") });
        recorder.begin_pass(&mut encoder, "vfx_gpu_simulate");
        recorder.end_pass(&mut encoder);
        recorder.begin_pass(&mut encoder, "vfx_gpu_sort");
        recorder.end_pass(&mut encoder);
        let submission = fixture.gpu.submit(encoder.finish())?;
        Ok::<_, GpuError>((Some(submission), submission))
    })
    .unwrap();

    let second = crate::engine::profile_gpu_submission(&mut world, &fixture.gpu, |recorder| {
        let mut encoder = fixture
            .gpu
            .create_command_encoder(&CommandEncoderDescriptor { label: Some("water") });
        recorder.begin_pass(&mut encoder, "water_cascades");
        recorder.end_pass(&mut encoder);
        let submission = fixture.gpu.submit(encoder.finish())?;
        Ok::<_, GpuError>((Some(submission), submission))
    })
    .unwrap();

    assert_eq!(fixture.raw.writes(first).len(), 4);
    assert_eq!(fixture.raw.writes(second).len(), 2);
    ready(&fixture, first, &[100, 250, 300, 400]);
    ready(&fixture, second, &[500, 700]);
    let completed = world.resource_mut::<GpuProfiler>().resolve(&fixture.gpu).unwrap();
    let names: Vec<&str> = completed
        .iter()
        .flat_map(|frame| frame.passes.iter().map(|pass| pass.name.as_str()))
        .collect();
    assert_eq!(names, ["vfx_gpu_simulate", "vfx_gpu_sort", "water_cascades"]);
    assert_eq!(world.resource::<GpuProfiler>().dropped_frames(), 0);
    fixture.assert_no_blocking_calls();
}

#[test]
fn profile_gpu_submission_cancels_on_error_and_respects_config_toggle() {
    use acacia_gpu::api::CommandEncoderDescriptor;

    let fixture = Fixture::new();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(GpuProfiler::with_limits(&fixture.gpu, 4, 1).unwrap());
    world.insert_resource(acacia_app::PendingGpuPassTimings(Vec::new()));

    let err: Result<(), &'static str> = crate::engine::profile_gpu_submission(&mut world, &fixture.gpu, |recorder| {
        let mut encoder = fixture
            .gpu
            .create_command_encoder(&CommandEncoderDescriptor { label: Some("fail") });
        recorder.begin_pass(&mut encoder, "vfx_gpu_simulate");
        Err("boom")
    });
    assert_eq!(err, Err("boom"));
    assert_eq!(
        world.resource::<GpuProfiler>().free.len(),
        1,
        "failed submission must release its slot"
    );

    let config = acacia_profiler::ProfilerConfig {
        enabled: true,
        gpu_profiling: false,
        ..Default::default()
    };
    world.insert_resource(acacia_app::ProfilerConfigRes(config));
    let skipped = crate::engine::profile_gpu_submission(&mut world, &fixture.gpu, |recorder| {
        let mut encoder = fixture.gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("disabled"),
        });
        recorder.begin_pass(&mut encoder, "water_cascades");
        recorder.end_pass(&mut encoder);
        let submission = fixture.gpu.submit(encoder.finish())?;
        Ok::<_, GpuError>((Some(submission), submission))
    })
    .unwrap();
    assert!(
        fixture.raw.writes(skipped).is_empty(),
        "disabled GPU profiling must not write timestamps"
    );
    assert_eq!(world.resource::<GpuProfiler>().free.len(), 1);
    fixture.assert_no_blocking_calls();
}
