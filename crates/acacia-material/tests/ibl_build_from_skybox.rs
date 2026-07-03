//! Production IBL builder coverage.
//!
//! Proves that `build_ibl_from_skybox` (the system registered by
//! `PbrPlugin`) constructs the three `acacia-light` IBL resources from the
//! active skybox cubemap so the deferred lighting pass's `HAS_IBL` variant
//! activates. The pipeline-variant selection in `pbr_features.rs` builds
//! the group-6 IBL bind group iff `IblPrefilteredEnv`, `IblBrdfLut`, and
//! `IblDiffuseIrradiance` are all present as resources, so asserting their
//! presence after the builder runs is exactly the activation condition.
//!
//! These tests require a real GPU (the builder runs compute convolutions)
//! and intentionally do NOT skip: a Metal adapter is available on the
//! target. `GpuDevice::new` is unwrapped so a missing adapter fails loudly
//! rather than passing vacuously.

use std::sync::mpsc;

use acacia_ecs::World;
use acacia_gpu::{GpuDevice, TextureDescriptor, TextureHandle, TextureStore};
use acacia_material::{build_ibl_from_skybox, IblBuildState};
use acacia_render::skybox::Skybox;
use acacia_render::{IblBrdfLut, IblDiffuseIrradiance, IblPrefilteredEnv, IRRADIANCE_FACE_SIZE};

fn gpu() -> GpuDevice {
    GpuDevice::new(None).expect("a GPU adapter is required for the IBL builder test")
}

fn half_le_bytes(v: f32) -> [u8; 2] {
    half::f16::from_f32(v).to_bits().to_le_bytes()
}

/// Create a constant-color cubemap in the texture store and return its
/// handle. Constant color lets the irradiance readback assert the GPU
/// convolution ran against this exact texture.
fn create_skybox_cube(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    color: [f32; 3],
) -> TextureHandle {
    let face_size = 16u32;
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "ibl_build_test_skybox",
            size: wgpu::Extent3d {
                width: face_size,
                height: face_size,
                depth_or_array_layers: 6,
            },
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    let texture = textures.texture(handle).unwrap();
    let mut data = Vec::with_capacity((face_size * face_size * 8) as usize);
    for _ in 0..(face_size * face_size) {
        data.extend_from_slice(&half_le_bytes(color[0]));
        data.extend_from_slice(&half_le_bytes(color[1]));
        data.extend_from_slice(&half_le_bytes(color[2]));
        data.extend_from_slice(&half_le_bytes(1.0));
    }
    for face in 0..6u32 {
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(face_size * 8),
                rows_per_image: Some(face_size),
            },
            wgpu::Extent3d {
                width: face_size,
                height: face_size,
                depth_or_array_layers: 1,
            },
        );
    }
    handle
}

/// Read the center texel of irradiance face 0 as RGB. Proves the compute
/// convolution executed and wrote data (non-skipped GPU work).
fn read_irradiance_center(gpu: &GpuDevice, irr: &IblDiffuseIrradiance) -> [f32; 3] {
    let size = IRRADIANCE_FACE_SIZE;
    let unpadded = size * 8;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let total = (padded * size) as u64;

    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ibl_build_irr_readback"),
        size: total,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    // Copy only face 0 (base_array_layer = 0).
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &irr.texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size),
            },
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mid = size as usize / 2;
    let off = mid * padded as usize + mid * 8;
    let r = half::f16::from_bits(u16::from_le_bytes([mapped[off], mapped[off + 1]])).to_f32();
    let g = half::f16::from_bits(u16::from_le_bytes([mapped[off + 2], mapped[off + 3]])).to_f32();
    let b = half::f16::from_bits(u16::from_le_bytes([mapped[off + 4], mapped[off + 5]])).to_f32();
    [r, g, b]
}

fn ibl_present(world: &World) -> bool {
    world.get_resource::<IblBrdfLut>().is_some()
        && world.get_resource::<IblPrefilteredEnv>().is_some()
        && world.get_resource::<IblDiffuseIrradiance>().is_some()
}

/// The builder inserts all three IBL resources from the active skybox, runs
/// the GPU convolution against that exact cube, and does not rebuild when
/// the skybox is unchanged.
#[test]
fn builds_ibl_once_from_skybox_and_caches() {
    let gpu = gpu();
    let mut textures = TextureStore::new();
    let color = [0.4_f32, 0.6, 0.8];
    let cubemap = create_skybox_cube(&gpu, &mut textures, color);

    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(Skybox {
        cubemap,
        intensity: 1.0,
        enabled: true,
    });
    world.insert_resource(IblBuildState::default());

    // Before: the lighting pass would fall back to flat ambient.
    assert!(
        !ibl_present(&world),
        "IBL resources must be absent pre-build"
    );

    build_ibl_from_skybox(&mut world);

    // After: all three present -> deferred lighting selects the HAS_IBL
    // variant (this resource triplet is exactly what `pbr_features.rs`
    // checks before building the group-6 IBL bind group).
    assert!(
        ibl_present(&world),
        "all three IBL resources must exist after the build"
    );
    assert_eq!(
        world.resource::<IblBuildState>().build_count,
        1,
        "first run must perform exactly one build"
    );
    assert_eq!(
        world.resource::<IblBuildState>().built_for,
        Some(cubemap),
        "build state must record the skybox handle"
    );

    // Prove the GPU convolution actually ran against the skybox cube: a
    // constant environment integrates to ~itself. A skipped or no-op
    // dispatch would leave the cube at its zero-cleared default.
    let irr = world.resource::<IblDiffuseIrradiance>();
    let center = read_irradiance_center(world.resource::<GpuDevice>(), irr);
    for ch in 0..3 {
        assert!(
            (center[ch] - color[ch]).abs() < 0.05,
            "irradiance channel {ch}: expected ~{}, got {} (GPU convolution did not run on the skybox)",
            color[ch],
            center[ch]
        );
    }

    // Run again with the same skybox: the expensive build must be skipped.
    build_ibl_from_skybox(&mut world);
    assert_eq!(
        world.resource::<IblBuildState>().build_count,
        1,
        "unchanged skybox must not trigger a rebuild"
    );
}

/// A changed skybox cubemap handle (e.g. a reload) triggers exactly one
/// rebuild; the generational handle makes the change observable.
#[test]
fn rebuilds_when_skybox_handle_changes() {
    let gpu = gpu();
    let mut textures = TextureStore::new();
    let first = create_skybox_cube(&gpu, &mut textures, [0.2, 0.2, 0.2]);
    let second = create_skybox_cube(&gpu, &mut textures, [0.7, 0.5, 0.3]);
    assert_ne!(first, second, "distinct cubes must have distinct handles");

    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(Skybox {
        cubemap: first,
        intensity: 1.0,
        enabled: true,
    });
    world.insert_resource(IblBuildState::default());

    build_ibl_from_skybox(&mut world);
    assert_eq!(world.resource::<IblBuildState>().build_count, 1);

    // Swap the skybox to the second cube (mimics a skybox reload).
    world.resource_mut::<Skybox>().cubemap = second;

    build_ibl_from_skybox(&mut world);
    assert_eq!(
        world.resource::<IblBuildState>().build_count,
        2,
        "a changed skybox handle must rebuild"
    );
    assert_eq!(world.resource::<IblBuildState>().built_for, Some(second));
    assert!(ibl_present(&world));
}

/// No skybox / disabled skybox / placeholder handle leaves the IBL
/// resources absent so the lighting pass keeps its flat-ambient fallback.
#[test]
fn no_build_without_usable_skybox() {
    let gpu = gpu();
    let textures = TextureStore::new();

    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(IblBuildState::default());

    // No Skybox resource at all.
    build_ibl_from_skybox(&mut world);
    assert!(!ibl_present(&world));
    assert_eq!(world.resource::<IblBuildState>().build_count, 0);

    // Disabled skybox.
    world.insert_resource(Skybox {
        cubemap: TextureHandle::PLACEHOLDER,
        intensity: 1.0,
        enabled: false,
    });
    build_ibl_from_skybox(&mut world);
    assert!(!ibl_present(&world));

    // Enabled but placeholder cubemap.
    world.resource_mut::<Skybox>().enabled = true;
    build_ibl_from_skybox(&mut world);
    assert!(!ibl_present(&world));
    assert_eq!(world.resource::<IblBuildState>().build_count, 0);
}

/// `PbrPlugin` wires the builder into the schedule and inserts the
/// change-detection state, so production worlds get IBL without manual
/// setup.
#[test]
fn pbr_plugin_registers_builder_and_state() {
    use acacia_app::App;
    use acacia_material::PbrPlugin;

    let mut app = App::new();
    app.add_plugin(PbrPlugin);
    assert!(
        app.world.get_resource::<IblBuildState>().is_some(),
        "PbrPlugin must insert IblBuildState"
    );
}
