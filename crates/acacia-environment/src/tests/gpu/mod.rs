//! The atmosphere's lookup tables, built on the GPU by the passes the
//! environment hands the sky feature, and the sky captured after them and
//! projected to its irradiance, against the CPU model.

mod aerial;
mod aerial_apply;
mod capture;
mod capture_clouds;
mod capture_sh;
pub(crate) mod clouds;
mod reference;
mod sky;
mod sky_view;

use std::sync::Arc;

use acacia_app::App;
use acacia_core::Entity;
use acacia_gpu::api::*;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureHandle,
    TexturePool, TextureStore,
};
use acacia_render::RenderGraph;
use acacia_render3d::{EnvironmentPasses, SkyEnvironmentUpdate};
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::{build_shader_library, player_shader_registries, ShaderBackend};
use glam::{Vec3, Vec4};

use crate::atmosphere_luts::{AtmosphereLuts, MULTISCATTERING_SIZE, TRANSMITTANCE_SIZE};
use crate::{Atmosphere, AtmosphereMedium, EnvironmentPlugin};

const BUILD: [&str; 2] = ["atmosphere_transmittance", "atmosphere_multiscattering"];
const CAPTURE: &str = "environment_capture";

/// Errors are relative to the CPU value, and below this share of the
/// table's brightest value relative to that instead, so the dark texels of
/// rays through the whole atmosphere are not held to digits half floats
/// cannot store.
const ERROR_FLOOR: f32 = 0.01;
/// The transmittance shader's 64 midpoint steps against the CPU model's
/// 500 trapezoid steps, stored in half floats: twice the worst error
/// measured (0.0086, at the ground in the hazy atmosphere), rounded up.
const TRANSMITTANCE_TOLERANCE: f32 = 0.02;
/// The multi-scattering shader reads the sun's transmittance from the
/// table, filtered, where the CPU twin integrates it: twice the worst error
/// measured (0.0019), rounded up.
const MULTISCATTERING_TOLERANCE: f32 = 0.004;
/// The multi-scattering columns and rows compared: both ends and the middle
/// of the sun angles, from the ground to the top of the atmosphere.
const MULTISCATTERING_COLUMNS: [u32; 6] = [0, 8, 15, 16, 24, 31];
const MULTISCATTERING_ROWS: [u32; 4] = [0, 10, 21, 31];

fn app(gpu: &GpuDevice) -> App {
    let backends = ShaderBackend::tool_backends_for_target_os(std::env::consts::OS);
    // The sky is captured into the light crate's image-based lighting.
    let mut registries = player_shader_registries(&["acacia-environment3d"]);
    registries.push((
        "acacia-light3d",
        acacia_light3d::shader_registry::VARIANT_SETS,
    ));
    let library = build_shader_library(&registries, &backends)
        .expect("bake the environment shaders for the local backends");
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(TextureStore::new());
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_resource(ShaderVariantCache::new(Arc::new(library)));
    app.add_plugin(EnvironmentPlugin);
    app
}

/// Run `graph` with the world's stores, allocating what it does not import
/// from `pool`.
pub(crate) fn execute(
    app: &mut App,
    gpu: &GpuDevice,
    graph: &mut RenderGraph,
    pool: &mut TexturePool,
) {
    let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
    let groups = app.world.remove_resource::<BindGroupStore>().unwrap();
    graph
        .execute_with_world(
            gpu,
            pool,
            &mut BufferPool::new(),
            &mut textures,
            &mut buffers,
            &PipelineCache::new(),
            &groups,
            &SamplerCache::new(),
            &app.world,
        )
        .expect("run the atmosphere's passes");
    app.world.insert_resource(textures);
    app.world.insert_resource(buffers);
    app.world.insert_resource(groups);
}

/// Run a frame and the environment's share of a sky pipeline's frame
/// graph, returning the passes it held.
fn render(app: &mut App, gpu: &GpuDevice) -> Vec<String> {
    render_with(app, gpu, SkyEnvironmentUpdate::OnChange)
}

/// [`render`] for a pipeline that captures its sky again by `update`.
fn render_with(app: &mut App, gpu: &GpuDevice, update: SkyEnvironmentUpdate) -> Vec<String> {
    app.update();
    let mut graph = RenderGraph::frame_scoped(64, 64);
    graph.set_sample_count(1);
    graph.set_color_load();
    graph.set_depth_clear(true);
    let passes = Arc::clone(&app.world.resource::<EnvironmentPasses>().0);
    passes.build_frame(&mut graph, &app.world, update);
    let names = acacia_render::debug::pass_names(&graph)
        .into_iter()
        .map(str::to_owned)
        .collect();
    if graph.pass_count() > 0 {
        execute(app, gpu, &mut graph, &mut TexturePool::new());
    }
    names
}

/// The RGB of each texel of a half-float table, row by row.
fn read_table(app: &App, gpu: &GpuDevice, handle: TextureHandle, size: Extent3d) -> Vec<Vec3> {
    let textures = app.world.resource::<TextureStore>();
    read_texture(
        gpu,
        textures.texture(handle).expect("table texture"),
        0,
        size,
    )
}

/// The RGB of each texel of `mip_level` of a half-float texture, `size` at
/// that mip, row by row and layer by layer.
fn read_texture(gpu: &GpuDevice, texture: &Texture, mip_level: u32, size: Extent3d) -> Vec<Vec3> {
    read_texture_rgba(gpu, texture, mip_level, size)
        .into_iter()
        .map(Vec4::truncate)
        .collect()
}

fn read_texture_rgba(
    gpu: &GpuDevice,
    texture: &Texture,
    mip_level: u32,
    size: Extent3d,
) -> Vec<Vec4> {
    read_texture_bytes(gpu, texture, mip_level, size, 8)
        .as_chunks::<8>()
        .0
        .iter()
        .map(|texel| {
            let [r, g, b, a] = bytemuck::cast::<[u8; 8], [u16; 4]>(*texel)
                .map(|bits| half::f16::from_bits(bits).to_f32());
            Vec4::new(r, g, b, a)
        })
        .collect()
}

pub(crate) fn read_texture_bytes(
    gpu: &GpuDevice,
    texture: &Texture,
    mip_level: u32,
    size: Extent3d,
    texel_bytes: u32,
) -> Vec<u8> {
    let row_bytes = (size.width * texel_bytes).div_ceil(256) * 256;
    let staging = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("environment readback"),
            size: u64::from(row_bytes * size.height * size.depth_or_array_layers),
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        })
        .expect("readback buffer");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(size.height),
            },
        },
        size,
    );
    let submission = gpu.submit(encoder.finish()).expect("copy the texture");
    let bytes = pollster::block_on(gpu.read_buffer(&staging, 0..staging.size(), Some(submission)))
        .expect("read the texture back");
    bytes
        .chunks_exact(row_bytes as usize)
        .flat_map(|row| row[..(size.width * texel_bytes) as usize].iter().copied())
        .collect()
}

/// The worst error over `texels` of the table against `expected`, and
/// where it is.
fn worst_error(
    table: &[Vec3],
    width: u32,
    texels: &[[u32; 2]],
    expected: impl Fn(u32, u32) -> Vec3,
) -> (f32, String) {
    let reference: Vec<Vec3> = texels.iter().map(|&[x, y]| expected(x, y)).collect();
    let peak = reference
        .iter()
        .map(|value| value.max_element())
        .fold(0.0, f32::max);
    let floor = Vec3::splat(ERROR_FLOOR * peak);
    let mut worst = (0.0, String::new());
    for (&[x, y], expected) in texels.iter().zip(reference) {
        let actual = table[(y * width + x) as usize];
        let error = if actual.is_finite() {
            ((actual - expected).abs() / expected.max(floor)).max_element()
        } else {
            f32::INFINITY
        };
        if error >= worst.0 {
            worst = (
                error,
                format!("texel ({x}, {y}): GPU {actual:?}, CPU {expected:?}"),
            );
        }
    }
    worst
}

fn check_tables(app: &App, gpu: &GpuDevice, medium: &AtmosphereMedium) {
    let [transmittance, multiscattering] = app
        .world
        .resource::<AtmosphereLuts>()
        .textures()
        .expect("the tables are made");
    let size = [TRANSMITTANCE_SIZE.width, TRANSMITTANCE_SIZE.height];
    let table = read_table(app, gpu, transmittance, TRANSMITTANCE_SIZE);
    let texels: Vec<[u32; 2]> = (0..size[1])
        .flat_map(|y| (0..size[0]).map(move |x| [x, y]))
        .collect();
    let (error, at) = worst_error(&table, size[0], &texels, |x, y| {
        reference::transmittance(medium, x, y, size)
    });
    eprintln!("transmittance: worst error {error} at {at}");
    assert!(
        error <= TRANSMITTANCE_TOLERANCE,
        "transmittance error {error} exceeds {TRANSMITTANCE_TOLERANCE} at {at}"
    );

    let size = [MULTISCATTERING_SIZE.width, MULTISCATTERING_SIZE.height];
    let table = read_table(app, gpu, multiscattering, MULTISCATTERING_SIZE);
    let texels: Vec<[u32; 2]> = MULTISCATTERING_ROWS
        .iter()
        .flat_map(|&y| MULTISCATTERING_COLUMNS.map(|x| [x, y]))
        .collect();
    let (error, at) = worst_error(&table, size[0], &texels, |x, y| {
        reference::multiscattering(medium, x, y, size)
    });
    eprintln!("multi-scattering: worst error {error} at {at}");
    assert!(
        error <= MULTISCATTERING_TOLERANCE,
        "multi-scattering error {error} exceeds {MULTISCATTERING_TOLERANCE} at {at}"
    );
}

fn atmosphere(app: &mut App, entity: Entity) -> &mut Atmosphere {
    app.world.get_component_mut::<Atmosphere>(entity).unwrap()
}

/// The tables match the CPU model, are built only in the frames the
/// scene's medium changes, and not at all without a valid atmosphere; the
/// sky is captured after them.
fn check_atmosphere_tables(gpu: &GpuDevice) {
    let mut app = app(gpu);
    assert!(render(&mut app, gpu).is_empty());

    let built = [BUILD[0], BUILD[1], CAPTURE];
    let entity = app.world.spawn();
    app.world.insert(entity, Atmosphere::default());
    assert_eq!(render(&mut app, gpu), built);
    check_tables(&app, gpu, &Atmosphere::default().medium());
    assert!(render(&mut app, gpu).is_empty());

    atmosphere(&mut app, entity).haze = 4.0;
    let hazy = atmosphere(&mut app, entity).medium();
    assert_eq!(render(&mut app, gpu), built);
    check_tables(&app, gpu, &hazy);

    app.world.set_component_enabled::<Atmosphere>(entity, false);
    assert!(render(&mut app, gpu).is_empty());
    app.world.set_component_enabled::<Atmosphere>(entity, true);
    assert!(render(&mut app, gpu).is_empty());

    atmosphere(&mut app, entity).haze = f32::NAN;
    assert!(render(&mut app, gpu).is_empty());
    atmosphere(&mut app, entity).haze = 1.0;
    assert_eq!(render(&mut app, gpu), built);
}

/// The portable device, opened once for every test that runs on it, as the
/// linked one is. A device of its own per test had libtest threads opening
/// and closing devices while others named objects, and the Vulkan loader
/// faults walking its device list then.
pub(crate) fn portable_gpu() -> Option<GpuDevice> {
    static GPU: acacia_gpu_test_support::GpuTestHarness =
        acacia_gpu_test_support::GpuTestHarness::new();
    GPU.get_or_probe(|| {
        GpuDevice::new_with_config(&acacia_gpu::GraphicsConfig {
            backend: acacia_gpu::GraphicsBackendPreference::Wgpu,
            ..acacia_gpu_test_support::gpu_test_graphics_config()
        })
    })
}

#[test]
fn portable_atmosphere_tables_match_the_cpu_model() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    check_atmosphere_tables(&gpu);
}

#[test]
fn atmosphere_tables_match_the_cpu_model() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    check_atmosphere_tables(&gpu);
}

#[test]
fn portable_sky_view_matches_the_cpu_model() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    sky_view::check_sky_view(&gpu);
}

#[test]
fn sky_view_matches_the_cpu_model() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    sky_view::check_sky_view(&gpu);
}

#[test]
fn portable_physical_sky_matches_the_cpu_model() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    sky::check_physical_sky(&gpu);
}

#[test]
fn physical_sky_matches_the_cpu_model() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    sky::check_physical_sky(&gpu);
}

#[test]
fn portable_atmosphere_capture_matches_the_cpu_model() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    capture::check_atmosphere_capture(&gpu);
}

#[test]
fn atmosphere_capture_matches_the_cpu_model() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    capture::check_atmosphere_capture(&gpu);
}

#[test]
fn portable_cubemap_capture_holds_the_sky_drawn() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    capture::check_cubemap_capture(&gpu);
}

#[test]
fn cubemap_capture_holds_the_sky_drawn() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    capture::check_cubemap_capture(&gpu);
}

#[test]
fn portable_atmosphere_capture_projects_to_sh_irradiance() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    capture_sh::check_atmosphere_sh(&gpu);
}

#[test]
fn atmosphere_capture_projects_to_sh_irradiance() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    capture_sh::check_atmosphere_sh(&gpu);
}

#[test]
fn portable_cubemap_capture_projects_to_sh_irradiance() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    capture_sh::check_cubemap_sh(&gpu);
}

#[test]
fn cubemap_capture_projects_to_sh_irradiance() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    capture_sh::check_cubemap_sh(&gpu);
}

#[test]
fn aerial_volume_matches_finite_atmosphere_transport() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    aerial::qualify(&gpu);
}

#[test]
fn portable_aerial_volume_matches_finite_atmosphere_transport() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    aerial::qualify(&gpu);
}

#[test]
fn aerial_composite_preserves_rgb_transmission_and_coverage() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    aerial_apply::qualify(&gpu);
}

#[test]
fn portable_aerial_composite_preserves_rgb_transmission_and_coverage() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    aerial_apply::qualify(&gpu);
}

#[test]
fn atmosphere_zones_keep_views_and_capture_independent() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    sky_view::check_zoned_views(&gpu);
}

#[test]
fn portable_atmosphere_zones_keep_views_and_capture_independent() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    sky_view::check_zoned_views(&gpu);
}

#[test]
fn clouds_obey_transport_weather_wind_and_lifecycle() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    clouds::qualify(&gpu);
}

#[test]
fn portable_clouds_obey_transport_weather_wind_and_lifecycle() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    clouds::qualify(&gpu);
}

#[test]
fn clouds_scatter_sky_sh() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    clouds::qualify_ambient(&gpu);
}
#[test]
fn portable_clouds_scatter_sky_sh() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    clouds::qualify_ambient(&gpu);
}
#[test]
fn clouds_include_higher_scattering_orders() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    clouds::qualify_multiple(&gpu);
}
#[test]
fn portable_clouds_include_higher_scattering_orders() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    clouds::qualify_multiple(&gpu);
}

#[test]
fn clouds_reach_the_environment_capture() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    capture_clouds::qualify(&gpu);
}

#[test]
fn portable_clouds_reach_the_environment_capture() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    capture_clouds::qualify(&gpu);
}

#[test]
fn cloud_depth_stops_at_surfaces_and_preserves_msaa() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    cloud_depth::qualify(&gpu);
}

#[test]
fn portable_cloud_depth_stops_at_surfaces_and_preserves_msaa() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    cloud_depth::qualify(&gpu);
}

#[test]
fn cloud_reconstruction_rejects_transport_behind_surfaces() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    cloud_depth::qualify_silhouette(&gpu);
}

#[test]
fn portable_cloud_reconstruction_rejects_transport_behind_surfaces() {
    let Some(gpu) = portable_gpu() else {
        return;
    };
    cloud_depth::qualify_silhouette(&gpu);
}
