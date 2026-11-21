use std::{collections::HashSet, time::Duration};

use acacia_benchmark_support::{criterion_case, record_measurement};
use acacia_gpu::api::{
    Buffer, BufferDescriptor as DeviceBufferDescriptor, CommandEncoderDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor, Texture,
    TextureDescriptor as DeviceTextureDescriptor, TextureView, TextureViewDescriptor,
};
use acacia_gpu::{
    BufferDescriptor, BufferHandle, BufferPool, BufferStore, BufferUsages, Color, Extent3d,
    FrameUploadBatch, GpuDevice, GpuError, LoadOp, Operations, StoreOp, SubmissionId,
    TextureDimension, TextureFormat, TextureUsages, TimestampQueryPool,
};
use criterion::measurement::{Measurement, ValueFormatter};
use criterion::{Bencher, Criterion, SamplingMode, Throughput, criterion_group, criterion_main};

const BUFFER_COUNT: usize = 500;
const BUFFER_SIZES: [u64; 6] = [64, 256, 1_024, 4_096, 16_384, 65_536];
const SMALL_WRITE_COUNT: usize = 32;
const SMALL_WRITE_SIZE: usize = 64;
const GPU_UNAVAILABLE: &str = "ACACIA_BENCH_UNAVAILABLE:gpu";

struct FrameFixture {
    transfer_buffer: Buffer,
    small_write_buffers: Vec<Buffer>,
    small_write_payload: [u8; SMALL_WRITE_SIZE],
    _color_texture: Texture,
    color_view: TextureView,
    clear_color: Color,
}

impl FrameFixture {
    fn new(gpu: &GpuDevice, sample_seed: u64) -> Self {
        let transfer_buffer = gpu
            .create_buffer(&DeviceBufferDescriptor {
                label: Some("benchmark ordered transfer"),
                size: 4,
                usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            })
            .expect("create benchmark transfer buffer");
        let small_write_buffers = (0..SMALL_WRITE_COUNT)
            .map(|_| {
                gpu.create_buffer(&DeviceBufferDescriptor {
                    label: Some("benchmark frame small write"),
                    size: SMALL_WRITE_SIZE as u64,
                    usage: BufferUsages::COPY_DST | BufferUsages::UNIFORM,
                })
                .expect("create benchmark small-write buffer")
            })
            .collect();
        let mut small_write_payload = [0_u8; SMALL_WRITE_SIZE];
        for (index, value) in small_write_payload.iter_mut().enumerate() {
            *value = sample_seed.wrapping_add(index as u64) as u8;
        }
        let color_texture = gpu
            .create_texture(&DeviceTextureDescriptor {
                label: Some("benchmark clear target"),
                size: Extent3d {
                    width: 512,
                    height: 512,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .expect("create benchmark clear target");
        let color_view = color_texture.create_view(&TextureViewDescriptor::default());
        let clear_color = Color {
            r: (sample_seed & 0xff) as f64 / 255.0,
            g: ((sample_seed >> 8) & 0xff) as f64 / 255.0,
            b: ((sample_seed >> 16) & 0xff) as f64 / 255.0,
            a: 1.0,
        };
        Self {
            transfer_buffer,
            small_write_buffers,
            small_write_payload,
            _color_texture: color_texture,
            color_view,
            clear_color,
        }
    }

    fn submit_clear(&self, gpu: &GpuDevice, timestamps: &TimestampQueryPool) -> SubmissionId {
        let attachments = [Some(RenderPassColorAttachment {
            view: &self.color_view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(self.clear_color),
                store: StoreOp::Store,
            },
        })];
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("benchmark clear frame"),
        });
        timestamps.write_timestamp(&mut encoder, 0);
        {
            let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("benchmark clear pass"),
                color_attachments: &attachments,
                ..Default::default()
            });
        }
        timestamps.write_timestamp(&mut encoder, 1);
        gpu.submit(encoder.finish())
            .expect("submit benchmark clear")
    }

    fn submit_ordered_transfer(
        &self,
        gpu: &GpuDevice,
        timestamps: &TimestampQueryPool,
    ) -> SubmissionId {
        let mut first = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("benchmark ordered transfer first"),
        });
        timestamps.write_timestamp(&mut first, 0);
        first.write_buffer(&self.transfer_buffer, 0, &[1, 1, 1, 1]);
        timestamps.write_timestamp(&mut first, 1);
        let mut second = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("benchmark ordered transfer second"),
        });
        timestamps.write_timestamp(&mut second, 2);
        second.write_buffer(&self.transfer_buffer, 0, &[2, 2, 2, 2]);
        timestamps.write_timestamp(&mut second, 3);
        gpu.submit_ordered([first.finish(), second.finish()])
            .expect("submit benchmark ordered transfer")
    }

    fn submit_small_frame_writes(&self, gpu: &GpuDevice) {
        for buffer in &self.small_write_buffers {
            gpu.write_buffer(buffer, 0, &self.small_write_payload)
                .expect("submit benchmark small write");
        }
    }

    fn submit_batched_small_frame_writes(&self, gpu: &GpuDevice, uploads: &mut FrameUploadBatch) {
        for buffer in &self.small_write_buffers {
            uploads.write_buffer(buffer, 0, &self.small_write_payload);
        }
        assert!(uploads.submit(gpu).expect("submit benchmark upload batch"));
    }
}

fn gpu_or_exit() -> GpuDevice {
    match GpuDevice::new(None) {
        Ok(gpu) => gpu,
        Err(GpuError::NoAdapter(_)) => {
            eprintln!("{GPU_UNAVAILABLE}");
            std::process::exit(1);
        }
        Err(error) => panic!("initialize benchmark GPU: {error}"),
    }
}

fn acquire_buffers(
    store: &mut BufferStore,
    pool: Option<&mut BufferPool>,
    gpu: &GpuDevice,
    sample_rotation: usize,
) -> Vec<BufferHandle> {
    let mut handles = Vec::with_capacity(BUFFER_COUNT);
    match pool {
        Some(pool) => {
            for index in 0..BUFFER_COUNT {
                handles.push(pool.acquire(
                    store,
                    gpu,
                    &BufferDescriptor {
                        label: "benchmark pooled",
                        size: BUFFER_SIZES[(index + sample_rotation) % BUFFER_SIZES.len()],
                        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                    },
                ));
            }
        }
        None => {
            for index in 0..BUFFER_COUNT {
                handles.push(store.create(
                    gpu,
                    &BufferDescriptor {
                        label: "benchmark unpooled",
                        size: BUFFER_SIZES[(index + sample_rotation) % BUFFER_SIZES.len()],
                        usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                    },
                ));
            }
        }
    }
    handles
}

fn timestamp_pool(gpu: &GpuDevice) -> TimestampQueryPool {
    TimestampQueryPool::new(gpu, 4).unwrap_or_else(|| {
        eprintln!("{GPU_UNAVAILABLE}: timestamp queries are unsupported");
        std::process::exit(1);
    })
}

fn gpu_time(
    bencher: &mut Bencher<'_>,
    gpu: &GpuDevice,
    timestamps: &TimestampQueryPool,
    query_count: u32,
    mut workload: impl FnMut() -> SubmissionId,
) {
    let period = TimestampQueryPool::timestamp_period_ns(gpu).expect("GPU timestamp period");
    bencher.iter_custom(|iterations| {
        let mut nanoseconds = 0.0;
        for _ in 0..iterations {
            let submitted = workload();
            gpu.wait_for(submitted)
                .expect("wait for timestamped workload");
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            let result = loop {
                if let Some(result) = timestamps
                    .read_completed(gpu, query_count, submitted)
                    .expect("read benchmark timestamps")
                {
                    break result;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "benchmark GPU timestamps did not become available"
                );
                std::thread::yield_now();
            };
            assert_eq!(result.values.len(), query_count as usize);
            let ticks = result
                .values
                .as_chunks::<2>()
                .0
                .iter()
                .fold(0_u64, |total, pair| {
                    let interval =
                        acacia_profiler::gpu::timestamp_delta(pair[0], pair[1], result.valid_bits)
                            .expect("benchmark timestamps advance without an ambiguous reset");
                    total
                        .checked_add(interval)
                        .expect("benchmark GPU tick overflow")
                });
            let elapsed = ticks as f64 * f64::from(period);
            assert!(
                elapsed > 0.0,
                "benchmark GPU work must advance its timestamp clock"
            );
            record_measurement("gpu-nanoseconds", elapsed);
            nanoseconds += elapsed;
        }
        Duration::from_secs_f64(nanoseconds / 1e9)
    });
}

fn transfer_metrics(gpu: &GpuDevice, mut workload: impl FnMut()) -> u64 {
    gpu.poll_wait()
        .expect("complete earlier benchmark transfers");
    let before = gpu.transfer_statistics();
    workload();
    gpu.poll_wait().expect("complete benchmark transfers");
    let transfer = gpu.transfer_statistics().since(before);
    let writes = transfer.staged_buffer_writes + transfer.direct_buffer_writes;
    let bytes = transfer.staged_buffer_bytes + transfer.direct_buffer_bytes;
    record_measurement("count", writes as f64);
    record_measurement("bytes", bytes as f64);
    writes
}

/// CPU-issued writes and buffer allocations are counted, not GPU execution intervals.
struct OperationCount;

impl Measurement for OperationCount {
    type Intermediate = ();
    type Value = u64;

    fn start(&self) {
        panic!("operation counts require iter_custom");
    }

    fn end(&self, (): ()) -> u64 {
        panic!("operation counts require iter_custom");
    }

    fn add(&self, left: &u64, right: &u64) -> u64 {
        left + right
    }
    fn zero(&self) -> u64 {
        0
    }
    fn to_f64(&self, value: &u64) -> f64 {
        *value as f64
    }
    fn formatter(&self) -> &dyn ValueFormatter {
        self
    }
}

impl ValueFormatter for OperationCount {
    fn scale_values(&self, _: f64, _: &mut [f64]) -> &'static str {
        "operations"
    }
    fn scale_throughputs(&self, _: f64, _: &Throughput, _: &mut [f64]) -> &'static str {
        "operations"
    }
    fn scale_for_machines(&self, _: &mut [f64]) -> &'static str {
        "operations"
    }
}

fn allocation_metrics(store: &BufferStore, handles: &[BufferHandle]) -> u64 {
    let bytes = handles
        .iter()
        .map(|handle| {
            store
                .get(*handle)
                .expect("newly allocated benchmark buffer")
                .size()
        })
        .sum::<u64>();
    record_measurement("count", handles.len() as f64);
    record_measurement("bytes", bytes as f64);
    handles.len() as u64
}

fn benchmark_suite(c: &mut Criterion) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before GPU benchmarks run");
    let sample_seed = samples.workload_seed("sample-3d-minimal").unwrap();
    let sample_rotation = sample_seed as usize % BUFFER_SIZES.len();
    let gpu = gpu_or_exit();
    acacia_benchmark_support::record_context("gpu-adapter", &format!("{:?}", gpu.adapter_info()));
    let frames = FrameFixture::new(&gpu, sample_seed);
    let mut frame_uploads = FrameUploadBatch::new();
    let mut unpooled_store = BufferStore::new();
    let mut pooled_store = BufferStore::new();
    let mut buffer_pool = BufferPool::new();
    let warm = acquire_buffers(
        &mut pooled_store,
        Some(&mut buffer_pool),
        &gpu,
        sample_rotation,
    );
    let mut known_pool_handles = warm.iter().copied().collect::<HashSet<_>>();
    for handle in warm {
        buffer_pool.release(handle);
    }
    gpu.poll_wait().expect("wait for benchmark warmup");

    let mut group = c.benchmark_group("gpu");
    group.sample_size(10);
    group.sampling_mode(SamplingMode::Flat);
    group.warm_up_time(Duration::from_millis(50));
    group.measurement_time(Duration::from_millis(50));
    criterion_case!(group, "gpu.render-clear-loop", |bencher| {
        let timestamps = timestamp_pool(&gpu);
        gpu_time(bencher, &gpu, &timestamps, 2, || {
            frames.submit_clear(&gpu, &timestamps)
        });
    });
    criterion_case!(group, "gpu.ordered-transfer-loop", |bencher| {
        let timestamps = timestamp_pool(&gpu);
        gpu_time(bencher, &gpu, &timestamps, 4, || {
            frames.submit_ordered_transfer(&gpu, &timestamps)
        });
    });
    group.finish();

    let mut counters = Criterion::default()
        .with_measurement(OperationCount)
        .configure_from_args();
    let mut group = counters.benchmark_group("gpu");
    group.sample_size(10);
    criterion_case!(group, "gpu.frame-small-writes.32", |bencher| {
        bencher.iter_custom(|iterations| {
            (0..iterations)
                .map(|_| transfer_metrics(&gpu, || frames.submit_small_frame_writes(&gpu)))
                .sum()
        });
    });
    criterion_case!(group, "gpu.frame-batched-writes.32", |bencher| {
        bencher.iter_custom(|iterations| {
            (0..iterations)
                .map(|_| {
                    transfer_metrics(&gpu, || {
                        frames.submit_batched_small_frame_writes(&gpu, &mut frame_uploads);
                    })
                })
                .sum()
        });
    });
    criterion_case!(group, "gpu.buffer-workload.unpooled", |bencher| {
        bencher.iter_custom(|iterations| {
            let mut allocations = 0;
            for _ in 0..iterations {
                let handles = acquire_buffers(&mut unpooled_store, None, &gpu, sample_rotation);
                allocations += allocation_metrics(&unpooled_store, &handles);
                for handle in handles.into_iter().rev() {
                    unpooled_store.destroy(handle).expect("live buffer handle");
                }
                gpu.poll_wait().expect("wait for unpooled workload");
            }
            allocations
        });
    });
    criterion_case!(group, "gpu.buffer-workload.pooled", |bencher| {
        bencher.iter_custom(|iterations| {
            let mut allocations = 0;
            for _ in 0..iterations {
                let handles = acquire_buffers(
                    &mut pooled_store,
                    Some(&mut buffer_pool),
                    &gpu,
                    sample_rotation,
                );
                let created = handles
                    .iter()
                    .copied()
                    .filter(|handle| !known_pool_handles.contains(handle))
                    .collect::<Vec<_>>();
                allocations += allocation_metrics(&pooled_store, &created);
                for handle in handles {
                    known_pool_handles.insert(handle);
                    buffer_pool.release(handle);
                }
                gpu.poll_wait().expect("wait for pooled workload");
            }
            allocations
        });
    });
    group.finish();

    drop(buffer_pool);
    drop(pooled_store);
    drop(unpooled_store);
    drop(frames);
    gpu.poll_and_destroy()
        .expect("destroy benchmark GPU after completion");
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
