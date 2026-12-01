use std::time::{Duration, Instant};

use acacia_gpu::{GpuDevice, TimestampQueryPool, api::CommandEncoderDescriptor};
use acacia_profiler::tracy_gpu::TracyGpuContext;
use acacia_rhi::BackendId;

pub(super) fn calibrate(gpu: &GpuDevice, period_ns: f32) -> Option<TracyGpuContext> {
    // Tracy has no Metal context kind, and WGPU does not expose the native API
    // through this RHI contract. Acacia's own nonblocking timings remain usable.
    if gpu.backend().id != BackendId::VULKAN {
        return None;
    }
    // Calibration is confined to profiler creation. Polling has a finite budget
    // and never calls the general buffer readback or a GPU wait operation.
    // The dedicated pool cannot be reused by a frame if calibration times out.
    let pool = TimestampQueryPool::new(gpu, 1)?;
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("Tracy startup clock calibration"),
    });
    pool.write_timestamp(&mut encoder, 0);
    let submission = gpu.submit(encoder.finish()).ok()?;
    let deadline = Instant::now() + Duration::from_millis(50);
    loop {
        match pool.read_completed(gpu, 1, submission) {
            Ok(Some(result)) => {
                return TracyGpuContext::new_vulkan(
                    &gpu.backend().name,
                    *result.values.first()?,
                    result.valid_bits,
                    period_ns,
                );
            }
            Ok(None) if Instant::now() < deadline => std::thread::yield_now(),
            Ok(None) => {
                tracing::warn!("Tracy GPU clock calibration timed out; GPU reporting disabled");
                return None;
            }
            Err(error) => {
                tracing::warn!("Tracy GPU clock calibration unavailable: {error}");
                return None;
            }
        }
    }
}
