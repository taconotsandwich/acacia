use std::borrow::Cow;

use acacia_benchmark_support::criterion_case;
use acacia_gpu::{
    BufferDescriptor, BufferHandle, BufferPool, BufferStore, BufferUsages, GpuDevice, GpuError,
};
use criterion::{criterion_group, criterion_main, Criterion};

const BUFFER_COUNT: usize = 500;
const BUFFER_SIZES: [u64; 6] = [64, 256, 1_024, 4_096, 16_384, 65_536];
const GPU_UNAVAILABLE: &str = "ACACIA_BENCH_UNAVAILABLE:gpu";
const SHADER: &str = r#"
@group(0) @binding(0) var<storage, read_write> values: array<u32>;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < 4096u) {
        values[id.x] = values[id.x] + 1u;
    }
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    return vec4<f32>(positions[index], 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.1, 0.3, 0.7, 1.0);
}
"#;

struct FrameFixture {
    render_pipeline: wgpu::RenderPipeline,
    compute_pipeline: wgpu::ComputePipeline,
    compute_bind_group: wgpu::BindGroup,
    _compute_buffer: wgpu::Buffer,
    _color_texture: wgpu::Texture,
    color_view: wgpu::TextureView,
    clear_color: wgpu::Color,
}

impl FrameFixture {
    fn new(gpu: &GpuDevice, sample_seed: u64) -> Self {
        let device = gpu.device();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("benchmark.gpu.shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER)),
        });
        let render_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("benchmark.gpu.render-layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("benchmark.gpu.render-pipeline"),
            layout: Some(&render_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let compute_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("benchmark.gpu.compute-bind-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("benchmark.gpu.compute-layout"),
                bind_group_layouts: &[Some(&compute_layout)],
                immediate_size: 0,
            });
        let compute_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("benchmark.gpu.compute-pipeline"),
            layout: Some(&compute_pipeline_layout),
            module: &shader,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let compute_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("benchmark.gpu.compute-buffer"),
            size: 4_096 * 4,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let compute_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("benchmark.gpu.compute-bind-group"),
            layout: &compute_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: compute_buffer.as_entire_binding(),
            }],
        });
        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("benchmark.gpu.color"),
            size: wgpu::Extent3d {
                width: 512,
                height: 512,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let clear_color = wgpu::Color {
            r: (sample_seed & 0xff) as f64 / 255.0,
            g: ((sample_seed >> 8) & 0xff) as f64 / 255.0,
            b: ((sample_seed >> 16) & 0xff) as f64 / 255.0,
            a: 1.0,
        };
        Self {
            render_pipeline,
            compute_pipeline,
            compute_bind_group,
            _compute_buffer: compute_buffer,
            _color_texture: color_texture,
            color_view,
            clear_color,
        }
    }

    fn submit(&self, gpu: &GpuDevice, include_compute: bool) {
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("benchmark.gpu.frame"),
            });
        if include_compute {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("benchmark.gpu.compute-pass"),
                ..Default::default()
            });
            pass.set_pipeline(&self.compute_pipeline);
            pass.set_bind_group(0, Some(&self.compute_bind_group), &[]);
            pass.dispatch_workgroups(64, 1, 1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("benchmark.gpu.render-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(self.clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(&self.render_pipeline);
            pass.draw(0..3, 0..1);
        }
        gpu.submit(encoder.finish());
        gpu.poll_wait();
    }
}

fn gpu_or_exit() -> GpuDevice {
    match GpuDevice::new(None) {
        Ok(gpu) => gpu,
        Err(GpuError::NoAdapter) => {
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
                        label: "benchmark.pooled",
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
                        label: "benchmark.unpooled",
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
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["3d-minimal"])
        .expect("3d-minimal sample must be valid before GPU benchmarks run");
    let sample_seed = samples.workload_seed("3d-minimal").unwrap();
    let sample_rotation = sample_seed as usize % BUFFER_SIZES.len();
    let gpu = gpu_or_exit();
    let frames = FrameFixture::new(&gpu, sample_seed);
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
    gpu.poll_wait();

    let mut group = c.benchmark_group("gpu");
    group.sample_size(10);
    criterion_case!(group, "gpu.realtime-render-loop", |b| {
        b.iter(|| frames.submit(&gpu, false));
    });
    criterion_case!(group, "gpu.compute-render-loop", |b| {
        b.iter(|| frames.submit(&gpu, true));
    });
    criterion_case!(group, "gpu.buffer-workload.unpooled", |b| {
        b.iter(|| {
            let handles = acquire_buffers(&mut unpooled_store, None, &gpu, sample_rotation);
            for handle in handles.into_iter().rev() {
                unpooled_store.destroy(handle).expect("live buffer handle");
            }
            gpu.poll_wait();
        });
    });
    criterion_case!(group, "gpu.buffer-workload.pooled", |b| {
        b.iter(|| {
            let handles = acquire_buffers(
                &mut pooled_store,
                Some(&mut buffer_pool),
                &gpu,
                sample_rotation,
            );
            for handle in handles {
                buffer_pool.release(handle);
            }
            gpu.poll_wait();
        });
    });
    group.finish();

    drop(buffer_pool);
    drop(pooled_store);
    drop(unpooled_store);
    drop(frames);
    gpu.poll_and_destroy();
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
