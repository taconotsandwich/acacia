use super::*;
use crate::render_feature::resources::LightDrawResources2D;
use acacia_gpu::api as gpu;

mod cookies;

struct Fixture {
    gpu: acacia_gpu::GpuDevice,
    library: acacia_shader::ShaderLibrary,
    light_layout: gpu::BindGroupLayout,
    color: gpu::TextureView,
    normal: gpu::TextureView,
    shadow: gpu::TextureView,
    cookies: LightCookies2D,
}

impl Fixture {
    fn new(gpu: acacia_gpu::GpuDevice) -> Self {
        let library = acacia_shader_aot::build_shader_library(
            &[("acacia-light2d", crate::shader_registry::VARIANT_SETS)],
            &[acacia_core::ShaderBackend::native_for_target_os(std::env::consts::OS)],
        )
        .unwrap();
        let light_layout = light_layout(&gpu, acacia_rhi::ShaderStages::FRAGMENT);
        let view = |format| {
            gpu.create_texture(
                &acacia_rhi::TextureDescriptor::new(
                    acacia_rhi::Extent3d {
                        width: 4,
                        height: 4,
                        depth_or_array_layers: 1,
                    },
                    acacia_rhi::TextureDimension::D2,
                    format,
                    acacia_rhi::TextureUsages::TEXTURE_BINDING,
                )
                .with_label("light draw resource fixture"),
            )
            .unwrap()
            .create_view(&acacia_rhi::TextureViewDescriptor::default())
        };
        let color = view(acacia_rhi::TextureFormat::Rgba8Unorm);
        let normal = view(acacia_rhi::TextureFormat::Rgba16Float);
        let shadow = view(acacia_rhi::TextureFormat::R32Float);
        Self {
            gpu,
            library,
            light_layout,
            color,
            normal,
            shadow,
            cookies: LightCookies2D::new(),
        }
    }

    fn draw(
        &self,
        feature: &AcaciaLightRenderFeature2D,
        encoded: bool,
        background: Option<acacia_rhi::Color>,
        format: acacia_rhi::TextureFormat,
        camera: [f32; 4],
    ) -> LightDrawResources2D {
        let key = acacia_shader::VariantKey::new("light2d", light2d_defines(encoded));
        let background_uniform = background.map_or([0.0; 4], |color| {
            [color.r as f32, color.g as f32, color.b as f32, color.a as f32]
        });
        let view_buffer = self
            .gpu
            .create_buffer_init(&gpu::BufferInitDescriptor {
                label: Some("light draw fixture view"),
                contents: bytemuck::bytes_of(&[camera, background_uniform, [0.0; 4]]),
                usage: acacia_rhi::BufferUsages::UNIFORM,
            })
            .unwrap();
        build_draw_resources(
            &self.gpu,
            self.library.package(&key).unwrap(),
            &self.light_layout,
            &self.color,
            &self.normal,
            &self.shadow,
            self.cookies.binding(&self.gpu).unwrap(),
            &view_buffer,
            background,
            format,
            &mut feature.resources.lock().expect("light pipeline cache poisoned"),
        )
        .unwrap()
    }
}

fn light_layout(gpu: &acacia_gpu::GpuDevice, visibility: acacia_rhi::ShaderStages) -> gpu::BindGroupLayout {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }])
        .with_label("light draw fixture storage"),
    )
    .unwrap()
}

#[test]
fn repeated_light_draws_reuse_the_pipeline_with_fresh_view_and_texture_bindings() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let fixture = Fixture::new(gpu);
    let feature = AcaciaLightRenderFeature2D::new();
    let first = fixture.draw(
        &feature,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        [0.0; 4],
    );
    let second = fixture.draw(
        &feature,
        false,
        Some(acacia_rhi::Color::WHITE),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        [1.0; 4],
    );
    assert!(
        first.pipeline == second.pipeline,
        "reuse the static light pipeline across camera draws"
    );
    assert!(
        first.view_bind_group != second.view_bind_group,
        "each camera keeps its own uniform binding"
    );
    assert!(
        first.sprite_bind_group != second.sprite_bind_group,
        "resolve the current graph textures for each draw"
    );
}

#[test]
fn light_pipeline_reuse_respects_format_blending_package_and_light_layout() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = Fixture::new(gpu);
    let feature = AcaciaLightRenderFeature2D::new();
    let draw =
        |fixture: &Fixture, encoded, background, format| fixture.draw(&feature, encoded, background, format, [0.0; 4]);
    let first = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    let plain = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8Unorm,
    );
    let encoded = draw(
        &fixture,
        true,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8Unorm,
    );
    let loading = draw(&fixture, false, None, acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    assert!(first.pipeline != plain.pipeline);
    assert!(plain.pipeline != encoded.pipeline);
    assert!(first.pipeline != loading.pipeline);
    let repeated = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    assert!(
        first.pipeline == repeated.pipeline,
        "retain the matching pipeline across other output variants"
    );
    fixture.light_layout = light_layout(&fixture.gpu, acacia_rhi::ShaderStages::FRAGMENT);
    let rebound = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    assert!(
        first.pipeline == rebound.pipeline,
        "structurally identical light layouts share the cached pipeline"
    );
    fixture.light_layout = light_layout(
        &fixture.gpu,
        acacia_rhi::ShaderStages::VERTEX | acacia_rhi::ShaderStages::FRAGMENT,
    );
    let changed = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    assert!(
        first.pipeline != changed.pipeline,
        "a structurally different light layout requires its own pipeline"
    );
}

const FLAT_NORMAL_F16: [u8; 8] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x3C, 0x00, 0x3C];
const ZERO_NORMAL_F16: [u8; 8] = [0x00; 8];

fn block_on_gpu<F: std::future::Future>(gpu: &acacia_gpu::GpuDevice, future: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(output) => return output,
            std::task::Poll::Pending => {
                gpu.poll().expect("poll GPU device");
                std::thread::yield_now();
            }
        }
    }
}

fn render_light2d_pass(
    gpu: &acacia_gpu::GpuDevice,
    width: u32,
    height: u32,
    normal_texel_f16: [u8; 8],
    viewport: LightViewport2D,
    light_pos: glam::Vec2,
    light: crate::PointLight2D,
) -> Vec<u8> {
    let mut world = light_world(gpu, viewport);
    spawn_light(&mut world, light_pos, 0.0, light);
    draw_light_world(gpu, &mut world, width, height, normal_texel_f16)
}

/// A world the light pass can draw, with the baked light2d shaders, its
/// resources, an empty `RuntimeTextureRegistry` and `viewport`, but no light.
fn light_world(gpu: &acacia_gpu::GpuDevice, viewport: LightViewport2D) -> acacia_ecs::World {
    let library = std::sync::Arc::new(
        acacia_shader_aot::build_shader_library(
            &[("acacia-light2d", crate::shader_registry::VARIANT_SETS)],
            &[acacia_core::ShaderBackend::native_for_target_os(std::env::consts::OS)],
        )
        .expect("build baked light2d shader library"),
    );
    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_ecs::transform2d::WorldTransform2D>("WorldTransform2D");
    world.register_component::<crate::AmbientLight>("AmbientLight");
    world.register_component::<crate::DirectionalLight2D>("DirectionalLight2D");
    world.register_component::<crate::PointLight2D>("PointLight2D");
    world.register_component::<crate::SpotLight2D>("SpotLight2D");
    world.insert_resource(gpu.clone());
    world.insert_resource(acacia_shader::ShaderVariantCache::new(library));
    world.insert_resource(acacia_render::RenderTargetSettings::default());
    world.insert_resource(LightBuffer2D::new(gpu).expect("create light buffer"));
    world.insert_resource(LightCookies2D::new());
    world.insert_resource(acacia_gpu::RuntimeTextureRegistry::new());
    world.insert_resource(viewport);
    world
}

/// Spawn `light` at `position`, turned by `rotation` radians.
fn spawn_light(
    world: &mut acacia_ecs::World,
    position: glam::Vec2,
    rotation: f32,
    light: impl acacia_ecs::Component,
) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(position, rotation, glam::Vec2::ONE),
    );
    world.add_component(entity, light);
    entity
}

/// Prepare and draw one frame of `world`'s lights over a white sprite whose
/// normal attachment holds `normal_texel_f16`, and read the lit output.
fn draw_light_world(
    gpu: &acacia_gpu::GpuDevice,
    world: &mut acacia_ecs::World,
    width: u32,
    height: u32,
    normal_texel_f16: [u8; 8],
) -> Vec<u8> {
    crate::cookies::prepare_light_cookies_2d(world);
    let viewport = *world.resource::<LightViewport2D>();
    crate::frame_prep::prepare_lights_2d(world, Some(viewport));

    let mut textures = acacia_gpu::TextureStore::new();
    let sprite_color = textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8UnormSrgb,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("light2d.test.sprite_color"),
    );
    let white = vec![255u8; (width * height * 4) as usize];
    textures
        .write(
            gpu,
            sprite_color,
            &white,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .expect("write sprite_color");

    let sprite_normal = textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba16Float,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("light2d.test.sprite_normal"),
    );
    let normal_bytes: Vec<u8> = normal_texel_f16
        .iter()
        .copied()
        .cycle()
        .take((width * height * 8) as usize)
        .collect();
    textures
        .write(
            gpu,
            sprite_normal,
            &normal_bytes,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
                rows_per_image: Some(height),
            },
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .expect("write sprite_normal");

    let shadow_w = crate::shadow_pass::SHADOW_ANGLE_SAMPLES;
    let shadow_h = crate::shadow_pass::SHADOW_LIGHT_SLOTS;
    let shadow_map = textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: shadow_w,
                height: shadow_h,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::R32Float,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("light2d.test.shadow_map"),
    );
    let shadow_bytes = vec![0u8; (shadow_w * shadow_h * 4) as usize];
    textures
        .write(
            gpu,
            shadow_map,
            &shadow_bytes,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(shadow_w * 4),
                rows_per_image: Some(shadow_h),
            },
            acacia_rhi::Extent3d {
                width: shadow_w,
                height: shadow_h,
                depth_or_array_layers: 1,
            },
        )
        .expect("write shadow_map");

    let target = textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8UnormSrgb,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT | acacia_rhi::TextureUsages::COPY_SRC,
        )
        .with_label("light2d.test.output"),
    );

    world.insert_resource(textures);

    let mut graph = acacia_render::engine::RhiRenderGraph::new(width, height);
    graph.import_texture("sprite_color", sprite_color);
    graph.import_texture("sprite_normal", sprite_normal);
    graph.import_texture(SHADOW_MAP_2D_NAME, shadow_map);
    graph.import_texture(acacia_render::FRAME_TARGET_GRAPH_OUTPUT, target);
    graph.set_clear_color(acacia_rhi::Color::BLACK);
    acacia_render::engine::run_feature_passes(&AcaciaLightRenderFeature2D::default(), &mut graph, world);
    graph.set_output(acacia_render::FRAME_TARGET_GRAPH_OUTPUT);

    let mut textures = world
        .remove_resource::<acacia_gpu::TextureStore>()
        .expect("texture store");
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let pipeline_cache = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();
    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipeline_cache,
            &bind_groups,
            &samplers,
            world,
        )
        .expect("execute light2d pass");

    block_on_gpu(
        gpu,
        acacia_gpu::read_texture_rgba8(gpu, textures.texture(target).expect("output texture"), width, height),
    )
}

fn rgba_at(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * width + x) * 4) as usize;
    [pixels[idx], pixels[idx + 1], pixels[idx + 2], pixels[idx + 3]]
}

#[test]
fn zero_normal_attachment_lights_as_flat_without_nan() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let viewport = LightViewport2D {
        world_rect: [-8.0, -8.0, 8.0, 8.0],
        cam_uniform: [0.0, 0.0, 8.0, 8.0],
        pixel_grid: [0.0; 4],
        ..Default::default()
    };
    let light = crate::PointLight2D::default()
        .with_intensity(2.0)
        .and_then(|l| l.with_radius(8.0))
        .unwrap();
    let flat = render_light2d_pass(&gpu, 16, 16, FLAT_NORMAL_F16, viewport, glam::Vec2::ZERO, light.clone());
    let zero = render_light2d_pass(&gpu, 16, 16, ZERO_NORMAL_F16, viewport, glam::Vec2::ZERO, light);
    let flat_center = rgba_at(&flat, 16, 8, 8);
    let zero_center = rgba_at(&zero, 16, 8, 8);
    assert!(
        flat_center[0] > 150,
        "expected bright lit center for flat normal, got {flat_center:?}"
    );
    assert_eq!(
        zero_center, flat_center,
        "zero normal attachment must fall back to flat (0, 0, 1) without NaN"
    );
    assert_eq!(zero, flat, "entire image with zero normal must match flat normal");
}

#[test]
fn pixel_grid_quantization_gives_uniform_lit_art_pixels_at_4x_scale() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let viewport = LightViewport2D {
        world_rect: [-8.0, -4.0, 8.0, 4.0],
        cam_uniform: [0.0, 0.0, 8.0, 4.0],
        pixel_grid: [-8.0, -4.0, 1.0, 1.0],
        ..Default::default()
    };
    let light = crate::PointLight2D::default()
        .with_intensity(1.5)
        .and_then(|l| l.with_radius(10.0))
        .and_then(|l| l.with_falloff(1.0))
        .unwrap();
    let pixels = render_light2d_pass(
        &gpu,
        64,
        32,
        FLAT_NORMAL_F16,
        viewport,
        glam::Vec2::new(-2.5, 0.5),
        light,
    );

    let mut distinct_reds = std::collections::BTreeSet::new();
    for ay in 0..8 {
        for ax in 0..16 {
            let expected = rgba_at(&pixels, 64, ax * 4, ay * 4);
            distinct_reds.insert(expected[0]);
            for dy in 0..4 {
                for dx in 0..4 {
                    let got = rgba_at(&pixels, 64, ax * 4 + dx, ay * 4 + dy);
                    assert_eq!(
                        got, expected,
                        "art pixel ({ax}, {ay}) subpixel ({dx}, {dy}) diverged: got {got:?}, expected {expected:?}"
                    );
                }
            }
        }
    }
    assert!(
        distinct_reds.len() >= 4,
        "expected radial light variation across art pixels, got {distinct_reds:?}"
    );
}

#[test]
fn banded_falloff_and_world_locked_bayer_dither_survive_camera_pan() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let viewport_at = |cam_x: f32| LightViewport2D {
        world_rect: [cam_x - 8.0, -4.0, cam_x + 8.0, 4.0],
        cam_uniform: [cam_x, 0.0, 8.0, 4.0],
        pixel_grid: [cam_x - 8.0, -4.0, 1.0, 1.0],
        ..Default::default()
    };
    let light_pos = glam::Vec2::new(-62.5, 0.0);
    let base_light = crate::PointLight2D::default()
        .with_intensity(50.0)
        .and_then(|l| l.with_radius(100.0))
        .and_then(|l| l.with_falloff(1.0))
        .unwrap();

    let smooth = render_light2d_pass(
        &gpu,
        64,
        32,
        FLAT_NORMAL_F16,
        viewport_at(0.0),
        light_pos,
        base_light.clone(),
    );
    let banded = render_light2d_pass(
        &gpu,
        64,
        32,
        FLAT_NORMAL_F16,
        viewport_at(0.0),
        light_pos,
        base_light.clone().with_falloff_bands(4),
    );
    let dithered = render_light2d_pass(
        &gpu,
        64,
        32,
        FLAT_NORMAL_F16,
        viewport_at(0.0),
        light_pos,
        base_light.clone().with_falloff_bands(4).with_dither(1.0).unwrap(),
    );
    let panned = render_light2d_pass(
        &gpu,
        64,
        32,
        FLAT_NORMAL_F16,
        viewport_at(1.0),
        light_pos,
        base_light.with_falloff_bands(4).with_dither(1.0).unwrap(),
    );

    let smooth_drop = rgba_at(&smooth, 64, 7 * 4, 16)[0].saturating_sub(rgba_at(&smooth, 64, 9 * 4, 16)[0]);
    let banded_drop = rgba_at(&banded, 64, 7 * 4, 16)[0].saturating_sub(rgba_at(&banded, 64, 9 * 4, 16)[0]);
    assert!(
        smooth_drop < 15 && banded_drop >= 35,
        "falloff_bands=4 must quantize a discrete band step: smooth_drop={smooth_drop}, banded_drop={banded_drop}"
    );

    let col_reds: Vec<u8> = (0..8).map(|ay| rgba_at(&dithered, 64, 7 * 4, ay * 4)[0]).collect();
    let has_high = col_reds.iter().any(|&r| r >= 155);
    let has_low = col_reds.iter().any(|&r| r <= 135);
    assert!(
        has_high && has_low,
        "dither=1.0 must dither band transitions across art rows, got column reds {col_reds:?}"
    );
    for ay in 0..4 {
        assert_eq!(
            col_reds[ay] >= 150,
            col_reds[ay + 4] >= 150,
            "Bayer parity must repeat cleanly across y=0 without mirror seam: {col_reds:?}"
        );
    }

    for y in 0..32 {
        for x in 4..64 {
            let before = rgba_at(&dithered, 64, x, y);
            let after = rgba_at(&panned, 64, x - 4, y);
            assert_eq!(
                after, before,
                "Bayer dither swam on 1-art-px pan at ({x}, {y}): before={before:?}, after={after:?}"
            );
        }
    }
}

fn bayer4x4_centered(cx: i32, cy: i32) -> f32 {
    const BAYER: [f32; 16] = [
        0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0,
    ];
    let x = (cx as u32) & 3;
    let y = (cy as u32) & 3;
    (BAYER[(y * 4 + x) as usize] + 0.5) / 16.0 - 0.5
}

#[test]
fn odd_viewport_un_snapped_dither_matches_exact_bayer_pattern_at_camera_zero() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let size = 33u32;
    let half = size as f32 * 0.5;
    let half_i = (size / 2) as i32;
    let viewport = LightViewport2D {
        world_rect: [-half, -half, half, half],
        cam_uniform: [0.0, 0.0, half, half],
        pixel_grid: [0.0, 0.0, 0.0, 1.0],
        ..Default::default()
    };
    let radius = 10_000.0;
    for (label, light_pos, intensity) in [
        ("half-band checkerboard", glam::Vec2::new(0.0, -5000.0), 10_000.0),
        ("peak-cell phase", glam::Vec2::new(0.0, -9375.0), 20_000.0),
    ] {
        let light = crate::PointLight2D::default()
            .with_intensity(intensity)
            .and_then(|l| l.with_radius(radius))
            .and_then(|l| l.with_falloff(1.0))
            .and_then(|l| l.with_falloff_bands(1).with_dither(1.0))
            .unwrap();
        let pixels = render_light2d_pass(&gpu, size, size, FLAT_NORMAL_F16, viewport, light_pos, light);

        let mut mismatches = Vec::new();
        for py in 0..size {
            for px in 0..size {
                let cx = px as i32 - half_i;
                let cy = half_i - py as i32;
                let dist = (light_pos - glam::Vec2::new(cx as f32, cy as f32)).length();
                let att = (1.0 - dist / radius).clamp(0.0, 1.0);
                let expected_lit = (att + 0.5 + bayer4x4_centered(cx, cy)).floor() >= 1.0;
                let red = rgba_at(&pixels, size, px, py)[0];
                let got_lit = red >= 128;
                if got_lit != expected_lit {
                    mismatches.push((px, py, cx, cy, red, expected_lit));
                }
            }
        }
        assert!(
            mismatches.is_empty(),
            "odd {size}x{size} unsnapped dither ({label}) mismatched exact Bayer cells on '{}': \
             {} mismatches, first few: {:?}",
            gpu.adapter_info().name,
            mismatches.len(),
            &mismatches[..mismatches.len().min(8)],
        );
    }
}
