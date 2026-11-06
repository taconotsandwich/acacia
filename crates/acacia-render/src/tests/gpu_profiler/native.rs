use std::time::{Duration, Instant};

use acacia_gpu::{
    BufferUsages, GpuDevice, GraphicsFeatures,
    api::{Buffer, BufferDescriptor, CommandEncoderDescriptor},
};
use acacia_profiler::GpuFrameTimings;

use crate::GpuProfiler;

#[test]
fn native_collector_preserves_frame_ids_and_recycles_timestamp_slots() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let required =
        GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    if !gpu.features().contains(required) {
        eprintln!(
            "SKIP native collector: backend '{}' does not expose encoder timestamp queries",
            gpu.backend().name
        );
        return;
    }
    #[cfg(feature = "profiler-tracy-gpu")]
    let _tracy = LiveTracy::enable();

    let mut profiler = GpuProfiler::with_limits(&gpu, 2, 3)
        .expect("advertised timestamp support must initialize the native collector");
    #[cfg(feature = "profiler-tracy-gpu")]
    if gpu.backend().id == acacia_gpu::BackendId::VULKAN {
        assert!(
            profiler
                .tracy
                .as_ref()
                .is_some_and(|context| context.is_active()),
            "native Vulkan startup timestamp calibration must succeed"
        );
    }

    let buffer = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("native collector clear target"),
            size: 65_536,
            usage: BufferUsages::COPY_DST,
        })
        .unwrap();
    let expected = [
        (41, ["frame 41 first clear", "frame 41 second clear"]),
        (87, ["frame 87 first clear", "frame 87 second clear"]),
        (130, ["frame 130 first clear", "frame 130 second clear"]),
        (233, ["frame 233 first clear", "frame 233 second clear"]),
    ];
    let mut slots = Vec::new();
    for &(frame_number, names) in &expected[..3] {
        let slot = submit_clears(&gpu, &mut profiler, &buffer, frame_number, names);
        assert!(
            !slots.contains(&slot),
            "pending timestamp slots must stay owned"
        );
        slots.push(slot);
    }
    assert_eq!(profiler.pending.len(), 3);
    assert!(profiler.free.is_empty());
    // Even if the GPU is already finished, consumption must precede slot reuse.
    assert!(profiler.begin_frame(Some(199)).is_none());
    assert_eq!(profiler.dropped_frames(), 1);

    let mut completed = resolve_pending(&gpu, &mut profiler);
    assert_eq!(completed.len(), 3);
    assert_eq!(profiler.free.len(), 3);
    let available = *profiler.free.last().unwrap();
    let (frame_number, names) = expected[3];
    let reused = submit_clears(&gpu, &mut profiler, &buffer, frame_number, names);
    assert_eq!(reused, available);
    assert!(slots.contains(&reused));
    assert_eq!(
        profiler.frames.len(),
        3,
        "reuse must not allocate another slot"
    );
    completed.extend(resolve_pending(&gpu, &mut profiler));

    assert_eq!(completed.len(), expected.len());
    for (frame, (frame_number, names)) in completed.iter().zip(expected) {
        assert_eq!(frame.frame_number, frame_number);
        assert_eq!(frame.passes.len(), names.len());
        for (pass, name) in frame.passes.iter().zip(names) {
            assert_eq!(pass.name, name);
            assert!(
                pass.duration_us.is_finite() && pass.duration_us >= 0.0,
                "invalid duration for frame {frame_number}, {name}: {}",
                pass.duration_us
            );
        }
    }
    assert!(profiler.pending.is_empty());
    assert_eq!(profiler.free.len(), 3);
    assert_eq!(
        profiler.dropped_frames(),
        1,
        "completed samples must be valid"
    );
    assert!(!profiler.disabled);
    #[cfg(feature = "profiler-tracy-gpu")]
    if gpu.backend().id == acacia_gpu::BackendId::VULKAN {
        assert!(
            profiler
                .tracy
                .as_ref()
                .is_some_and(|context| context.is_active())
        );
    }
}

#[cfg(feature = "profiler-tracy-gpu")]
struct LiveTracy(bool);

#[cfg(feature = "profiler-tracy-gpu")]
impl LiveTracy {
    fn enable() -> Self {
        let previous = acacia_profiler::tracy::is_enabled();
        acacia_profiler::tracy::set_enabled(true);
        Self(previous)
    }
}

#[cfg(feature = "profiler-tracy-gpu")]
impl Drop for LiveTracy {
    fn drop(&mut self) {
        acacia_profiler::tracy::set_enabled(self.0);
    }
}

fn submit_clears(
    gpu: &GpuDevice,
    profiler: &mut GpuProfiler,
    buffer: &Buffer,
    frame_number: u64,
    names: [&str; 2],
) -> usize {
    let frame = profiler.begin_frame(Some(frame_number)).unwrap();
    let packets = names.iter().enumerate().flat_map(|(index, name)| {
        let mut encoder =
            gpu.create_command_encoder(&CommandEncoderDescriptor { label: Some(name) });
        encoder.clear_buffer(buffer, index as u64 * 32_768, Some(32_768));
        frame
            .wrap_pass(gpu, index, name, encoder.finish())
            .into_iter()
            .flatten()
    });
    let submission = gpu.submit_ordered(packets).unwrap();
    let slot = profiler.recording.unwrap().0;
    profiler.submitted(Some(submission), names.map(str::to_owned).to_vec());
    slot
}

fn resolve_pending(gpu: &GpuDevice, profiler: &mut GpuProfiler) -> Vec<GpuFrameTimings> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut completed = Vec::new();
    while !profiler.pending.is_empty() {
        assert!(
            Instant::now() < deadline,
            "native timestamp readback timed out with {} pending frames",
            profiler.pending.len()
        );
        completed.extend(profiler.resolve(gpu).expect("native timestamp readback"));
        if !profiler.pending.is_empty() {
            std::thread::yield_now();
        }
    }
    completed
}
