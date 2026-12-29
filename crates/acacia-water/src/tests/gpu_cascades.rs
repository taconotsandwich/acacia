use acacia_core::ShaderBackend;
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo, Texture};
use acacia_gpu_test_support::linked_gpu;
use acacia_rhi::{BufferDataLayout, BufferDescriptor, BufferUsages, Extent3d, Origin3d, TextureAspect};
use acacia_shader_aot::build_shader_library;
use glam::{Vec2, Vec3};

use crate::gpu::GpuWaveField;
use crate::gpu::pipelines::WavePipelines;
use crate::{CPU_RESOLUTION, OCEAN_CASCADES, PHYSICAL_CASCADE_COUNT, WaveField, WaveSpectrum};

// Absolute metres plus relative displacement: covers f32 shader arithmetic
// and Stockham's different summation order, without hiding missing waves.
const ABSOLUTE_TOLERANCE: f32 = 2.0e-4;
const RELATIVE_TOLERANCE: f32 = 2.0e-4;

fn pipelines(gpu: &GpuDevice) -> WavePipelines {
    let backends = ShaderBackend::tool_backends_for_target_os(std::env::consts::OS);
    let library = build_shader_library(&[("acacia-water", crate::shader_registry::variant_sets())], &backends)
        .expect("bake water shaders for the local backends");
    WavePipelines::new(gpu, &library).expect("water pipelines")
}

fn texture_samples(gpu: &GpuDevice, texture: &Texture, resolution: u32) -> Vec<Vec3> {
    let bytes = u64::from(resolution) * u64::from(resolution) * 16;
    let staging = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "water test readback",
            bytes,
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        ))
        .expect("water readback buffer");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(resolution * 16),
                rows_per_image: Some(resolution),
            },
        },
        Extent3d {
            width: resolution,
            height: resolution,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).expect("copy water texture");
    let bytes =
        pollster::block_on(gpu.read_buffer(&staging, 0..bytes, Some(submission))).expect("water texture readback");
    bytes
        .as_chunks::<16>()
        .0
        .iter()
        .map(|pixel| {
            let [x, y, z, _] = bytemuck::pod_read_unaligned::<[f32; 4]>(pixel);
            Vec3::new(x, y, z)
        })
        .collect()
}

#[test]
fn physical_cascades_match_cpu_field() {
    let Some(gpu) = linked_gpu() else { return };
    let pipelines = pipelines(&gpu);
    for (wind, direction, fetch, seed, choppiness) in [
        (8.0, Vec2::X, 100_000.0, 7, 1.0),
        (12.0, Vec2::new(0.6, 0.8), 50_000.0, 982, 0.3),
        (0.0, Vec2::X, 100_000.0, 19, 1.0),
    ] {
        let spectrum = WaveSpectrum::new(wind, direction, fetch);
        let physical = WaveField::new(&spectrum, &OCEAN_CASCADES[..PHYSICAL_CASCADE_COUNT], choppiness, seed);
        for visual_resolution in [64, 128, 256] {
            let visual =
                WaveField::with_resolution(&spectrum, &OCEAN_CASCADES, choppiness, seed, visual_resolution as usize);
            let mut field = GpuWaveField::new(&gpu, &pipelines, &spectrum, choppiness, seed, visual_resolution)
                .expect("four GPU water cascades");
            assert_eq!(field.cascades.len(), 4);
            let mut previous_samples: Vec<Option<Vec<Vec3>>> = vec![None; 4];
            for time in [0.0, 3.25, 3.25, 1_000_000_000.125] {
                let expected_physical = physical.evaluate(time);
                let expected_visual = visual.evaluate(time);
                let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor::default());
                field
                    .encode(&mut encoder, &pipelines, time)
                    .expect("encode water cascades");
                gpu.submit(encoder.finish()).expect("evaluate water cascades");
                let mut peak = 0.0_f32;
                for (index, cascade) in field.cascades.iter().enumerate() {
                    let expected = if index < PHYSICAL_CASCADE_COUNT {
                        &expected_physical
                    } else {
                        &expected_visual
                    };
                    let resolution = if index < PHYSICAL_CASCADE_COUNT {
                        CPU_RESOLUTION
                    } else {
                        visual_resolution as usize
                    };
                    assert_eq!(cascade.resolution as usize, resolution);
                    let samples = texture_samples(&gpu, &cascade.texture, cascade.resolution);
                    let retained = texture_samples(&gpu, &cascade.previous_texture, cascade.resolution);
                    assert_eq!(
                        retained,
                        previous_samples[index].as_ref().unwrap_or(&samples).as_slice(),
                        "previous cascade {index} must be the prior evaluation, seeded on first use"
                    );
                    assert_eq!(
                        retained,
                        texture_samples(&gpu, &cascade.previous_texture, cascade.resolution),
                        "readers must not consume previous deformation"
                    );
                    previous_samples[index] = Some(samples.clone());
                    for (cell, actual) in samples.into_iter().enumerate() {
                        let reference = expected.grid_point(index, cell % resolution, cell / resolution);
                        peak = peak.max(reference.abs().max_element());
                        let error = (actual - reference).abs().max_element();
                        let tolerance = ABSOLUTE_TOLERANCE + RELATIVE_TOLERANCE * reference.abs().max_element();
                        assert!(
                            actual.is_finite() && error <= tolerance,
                            "cascade {index}, cell {cell}, time {time}, visual resolution {visual_resolution}: error {error} m exceeds {tolerance} m; actual {actual:?}, CPU {reference:?}"
                        );
                    }
                }
                if wind > 0.0 {
                    assert!(peak > 1.0e-3, "the parity oracle must contain waves");
                }
            }
        }
    }
}

#[test]
fn update_gpu_water_records_water_cascades_in_gpu_profiler() {
    use std::sync::Arc;

    use acacia_ecs::{World, WorldTransform3D};
    use acacia_render::GpuProfiler;
    use acacia_rhi::GraphicsFeatures;
    use acacia_shader::ShaderVariantCache;

    use crate::gpu::{WaterGpuFields, update_gpu_water};
    use crate::{Water, WaterSurface};

    let Some(gpu) = linked_gpu() else { return };
    let required = GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    if !gpu.features().contains(required) {
        return;
    }
    let backends = ShaderBackend::tool_backends_for_target_os(std::env::consts::OS);
    let library = build_shader_library(&[("acacia-water", crate::shader_registry::variant_sets())], &backends)
        .expect("bake water shaders");

    let mut world = World::new();
    world.register_component::<WaterSurface>("WaterSurface");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.insert_resource(gpu.clone());
    world.insert_resource(ShaderVariantCache::new(Arc::new(library)));
    world.insert_resource(Water::default());
    world.insert_resource(WaterGpuFields::default());
    world.insert_resource(GpuProfiler::new(&gpu).expect("GPU profiler requires timestamps"));

    let entity = world.spawn();
    world.add_component(entity, WaterSurface::default());
    world.add_component(entity, WorldTransform3D::default());

    update_gpu_water(&mut world);
    gpu.poll_wait().expect("water cascades complete");
    let frames = world.resource_mut::<GpuProfiler>().resolve(&gpu).unwrap();
    let names: Vec<&str> = frames
        .iter()
        .flat_map(|frame| frame.passes.iter().map(|pass| pass.name.as_str()))
        .collect();
    assert!(
        names.contains(&"water_cascades"),
        "expected water_cascades timing, got {names:?}"
    );
    assert_eq!(world.resource::<GpuProfiler>().dropped_frames(), 0);

    assert!(world.despawn(entity));
    update_gpu_water(&mut world);
    gpu.poll_wait().expect("dry water frame completes");
    let dry = world.resource_mut::<GpuProfiler>().resolve(&gpu).unwrap();
    assert!(dry.is_empty(), "dry frames must not record water_cascades: {dry:?}");
}
