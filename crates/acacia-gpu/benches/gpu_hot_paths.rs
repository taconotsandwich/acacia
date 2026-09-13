use acacia_benchmark_support::criterion_case;
use acacia_gpu::api::{
    Buffer, BufferDescriptor as DeviceBufferDescriptor, CommandEncoderDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor, Texture,
    TextureDescriptor as DeviceTextureDescriptor, TextureView, TextureViewDescriptor,
};
use acacia_gpu::{
    BufferDescriptor, BufferHandle, BufferPool, BufferStore, BufferUsages, Color, Extent3d,
    FrameUploadBatch, GpuDevice, GpuError, LoadOp, Operations, StoreOp, TextureDimension,
    TextureFormat, TextureUsages,
};
use criterion::{criterion_group, criterion_main, Criterion};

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

    fn submit_clear(&self, gpu: &GpuDevice) {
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
        {
            let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("benchmark clear pass"),
                color_attachments: &attachments,
                ..Default::default()
            });
        }
        gpu.submit(encoder.finish())
            .expect("submit benchmark clear");
        gpu.poll_wait().expect("wait for benchmark clear");
    }

    fn submit_ordered_transfer(&self, gpu: &GpuDevice) {
        let mut first = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("benchmark ordered transfer first"),
        });
        first.write_buffer(&self.transfer_buffer, 0, &[1, 1, 1, 1]);
        let mut second = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("benchmark ordered transfer second"),
        });
        second.write_buffer(&self.transfer_buffer, 0, &[2, 2, 2, 2]);
        gpu.submit_ordered([first.finish(), second.finish()])
            .expect("submit benchmark ordered transfer");
        gpu.poll_wait().expect("wait for benchmark transfer");
    }

    fn submit_small_frame_writes(&self, gpu: &GpuDevice) {
        for buffer in &self.small_write_buffers {
            gpu.write_buffer(buffer, 0, &self.small_write_payload)
                .expect("submit benchmark small write");
        }
        gpu.poll_wait().expect("wait for benchmark small writes");
    }

    fn submit_batched_small_frame_writes(&self, gpu: &GpuDevice, uploads: &mut FrameUploadBatch) {
        for buffer in &self.small_write_buffers {
            uploads.write_buffer(buffer, 0, &self.small_write_payload);
        }
        assert!(uploads.submit(gpu).expect("submit benchmark upload batch"));
        gpu.poll_wait().expect("wait for benchmark upload batch");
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

fn benchmark_suite(c: &mut Criterion) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before GPU benchmarks run");
    let sample_seed = samples.workload_seed("sample-3d-minimal").unwrap();
    let sample_rotation = sample_seed as usize % BUFFER_SIZES.len();
    let gpu = gpu_or_exit();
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
    for handle in warm {
        buffer_pool.release(handle);
    }
    gpu.poll_wait().expect("wait for benchmark warmup");

    let mut group = c.benchmark_group("gpu");
    group.sample_size(10);
    criterion_case!(group, "gpu.render-clear-loop", |bencher| {
        bencher.iter(|| frames.submit_clear(&gpu));
    });
    criterion_case!(group, "gpu.ordered-transfer-loop", |bencher| {
        bencher.iter(|| frames.submit_ordered_transfer(&gpu));
    });
    criterion_case!(group, "gpu.frame-small-writes.32", |bencher| {
        bencher.iter(|| frames.submit_small_frame_writes(&gpu));
    });
    criterion_case!(group, "gpu.frame-batched-writes.32", |bencher| {
        bencher.iter(|| frames.submit_batched_small_frame_writes(&gpu, &mut frame_uploads));
    });
    criterion_case!(group, "gpu.buffer-workload.unpooled", |bencher| {
        bencher.iter(|| {
            let handles = acquire_buffers(&mut unpooled_store, None, &gpu, sample_rotation);
            for handle in handles.into_iter().rev() {
                unpooled_store.destroy(handle).expect("live buffer handle");
            }
            gpu.poll_wait().expect("wait for unpooled workload");
        });
    });
    criterion_case!(group, "gpu.buffer-workload.pooled", |bencher| {
        bencher.iter(|| {
            let handles = acquire_buffers(
                &mut pooled_store,
                Some(&mut buffer_pool),
                &gpu,
                sample_rotation,
            );
            for handle in handles {
                buffer_pool.release(handle);
            }
            gpu.poll_wait().expect("wait for pooled workload");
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
