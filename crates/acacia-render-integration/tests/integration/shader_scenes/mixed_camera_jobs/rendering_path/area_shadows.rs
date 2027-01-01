//! Rect and disc map shadows through the shared forward/deferred lighting.

use acacia_core::engine::ToScript;
use acacia_core::{Quaternion, Vector2};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_light3d::{DiscLight, RectLight, ShadowConfig, ShadowFilter};
use acacia_material::shadow_feature::ShadowDepthPipelineRes;
use glam::{Quat, Vec2, Vec3};

use super::super::{Extra, NO_EXTRA, SIZE, pixel, render, world_space_app};
use super::{FACE, FORWARD, face_view, shadow_occluder, white};

mod bias;
mod lifetime;

use bias::authored_slope;

#[derive(Clone, Copy, Debug)]
enum Shape {
    Rect(Vec2),
    Disc(f32),
}

fn area_light(app: &mut acacia_app::App, scene: Scene) -> acacia_ecs::Entity {
    let entity = app.world.spawn();
    match scene.shape {
        Shape::Rect(size) => app.world.add_component(
            entity,
            RectLight::default()
                .with_intensity(scene.power)
                .unwrap()
                .with_size(size.to_script())
                .unwrap()
                .with_casts_shadows(scene.casts_shadows),
        ),
        Shape::Disc(radius) => app.world.add_component(
            entity,
            DiscLight::default()
                .with_intensity(scene.power)
                .unwrap()
                .with_radius(radius)
                .unwrap()
                .with_casts_shadows(scene.casts_shadows),
        ),
    }
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + Vec3::new(-8.0, 0.0, 8.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4 + scene.yaw).to_script())
            .to_world(),
    );
    entity
}

#[derive(Clone, Copy)]
struct Scene {
    shape: Shape,
    casts_shadows: bool,
    blocker: Option<(f32, f32)>,
    filter: ShadowFilter,
    layered: bool,
    yaw: f32,
    power: f32,
}

fn area_pixel(gpu: &GpuDevice, samples: u32, scale: f32, extra: Extra, scene: Scene) -> [u8; 4] {
    let (mut app, target, camera, _) = world_space_app(gpu, samples, white(), extra);
    face_view(&mut app, camera, 12.0);
    app.world
        .resource_mut::<acacia_render::RenderTargetSettings>()
        .render_scale = scale;
    let mut config = app.world.resource_mut::<ShadowConfig>();
    config.filter = scene.filter;
    if scene.layered {
        app.world.resource_mut::<ShadowDepthPipelineRes>().point_cube_pipeline = None;
    }
    area_light(&mut app, scene);
    if let Some((distance, size)) = scene.blocker {
        shadow_occluder(&mut app, FACE + Vec3::new(-distance, 0.0, distance), size);
    }
    let rgba = pixel(&render(&mut app, &target, gpu), SIZE / 2);
    assert_eq!(rgba[3], 255, "the area-lit receiver must draw");
    rgba
}

fn configs() -> impl Iterator<Item = (u32, f32, Extra, bool)> {
    [1, 4].into_iter().flat_map(|samples| {
        [(FORWARD, 1.0), (FORWARD, 0.5), (NO_EXTRA, 1.0), (NO_EXTRA, 0.5)]
            .into_iter()
            .flat_map(move |(extra, scale)| {
                [false, true]
                    .into_iter()
                    .map(move |layered| (samples, scale, extra, layered))
            })
    })
}

#[test]
fn rect_and_disc_maps_occlude_and_obey_casts_shadows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale, extra, layered) in configs() {
        for shape in [Shape::Rect(Vec2::new(0.5, 0.25)), Shape::Disc(0.25)] {
            let scene = Scene {
                shape,
                casts_shadows: true,
                blocker: None,
                filter: ShadowFilter::Hard,
                layered,
                yaw: 0.0,
                power: 4000.0,
            };
            let lit = area_pixel(&gpu, samples, scale, extra, scene);
            let blocked = Scene {
                blocker: Some((4.0, 4.0)),
                ..scene
            };
            let shadow = area_pixel(&gpu, samples, scale, extra, blocked);
            let disabled = area_pixel(
                &gpu,
                samples,
                scale,
                extra,
                Scene {
                    casts_shadows: false,
                    ..blocked
                },
            );
            assert!(
                lit[1] >= shadow[1].saturating_add(64),
                "samples={samples} scale={scale} layered={layered} {shape:?}: lit={lit:?}, shadow={shadow:?}"
            );
            assert!(
                lit[1].abs_diff(disabled[1]) <= 4,
                "disabling map casting restores the lit receiver: lit={lit:?}, disabled={disabled:?}"
            );
        }
    }
}

#[test]
fn area_pcss_uses_both_rect_dimensions_and_disc_radius() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale, extra, layered) in configs() {
        for (small, large) in [
            (Shape::Rect(Vec2::splat(0.2)), Shape::Rect(Vec2::new(6.0, 0.2))),
            (Shape::Rect(Vec2::splat(0.2)), Shape::Rect(Vec2::new(0.2, 6.0))),
            (Shape::Disc(0.1), Shape::Disc(3.0)),
        ] {
            let scene = Scene {
                shape: small,
                casts_shadows: true,
                blocker: Some((4.0, 1.0)),
                filter: ShadowFilter::Pcss,
                layered,
                yaw: 0.0,
                power: 4000.0,
            };
            let sharp = area_pixel(&gpu, samples, scale, extra, scene);
            let sharp_lit = area_pixel(&gpu, samples, scale, extra, Scene { blocker: None, ..scene });
            let broad = Scene { shape: large, ..scene };
            let soft = area_pixel(&gpu, samples, scale, extra, broad);
            let broad_lit = area_pixel(&gpu, samples, scale, extra, Scene { blocker: None, ..broad });
            let close = area_pixel(
                &gpu,
                samples,
                scale,
                extra,
                Scene {
                    blocker: Some((1.0, 1.0)),
                    ..broad
                },
            );
            let visibility = |pixel: [u8; 4], lit: [u8; 4]| f32::from(pixel[1]) / f32::from(lit[1].max(1));
            assert!(
                visibility(soft, broad_lit) >= visibility(sharp, sharp_lit) + 0.15,
                "samples={samples} scale={scale} layered={layered} {small:?}->{large:?}: sharp={sharp:?}/{sharp_lit:?}, soft={soft:?}/{broad_lit:?}"
            );
            assert!(
                soft[1] >= close[1].saturating_add(8),
                "samples={samples} scale={scale} layered={layered} {large:?}: close={close:?}, far={soft:?}"
            );
            assert!(
                sharp_lit[1] >= 128 && broad_lit[1] >= 128,
                "unobstructed receivers stay lit: {sharp_lit:?}, {broad_lit:?}"
            );
        }
    }
}

#[test]
fn area_pcss_near_blocker_slope_bias_diagnostic() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let scene = Scene {
        shape: Shape::Rect(Vec2::new(6.0, 0.2)),
        casts_shadows: true,
        blocker: Some((1.0, 1.0)),
        filter: ShadowFilter::Pcss,
        layered: false,
        yaw: 0.0,
        power: 4000.0,
    };
    let mut observations = Vec::new();
    for (slope, extra) in [
        (
            1.5_f32,
            Extra {
                registries: &[],
                setup: |app| authored_slope(app, 1.5),
            },
        ),
        (
            0.0_f32,
            Extra {
                registries: &[],
                setup: |app| authored_slope(app, 0.0),
            },
        ),
    ] {
        let close = area_pixel(&gpu, 1, 1.0, extra, scene);
        let far = area_pixel(
            &gpu,
            1,
            1.0,
            extra,
            Scene {
                blocker: Some((4.0, 1.0)),
                ..scene
            },
        );
        observations.push((slope, close, far));
    }
    eprintln!("authored slope / close / far: {observations:?}");
    let (_, close, far) = observations[1];
    assert!(
        far[1] >= close[1].saturating_add(8),
        "zero-slope control retains the original near/far threshold: close={close:?}, far={far:?}"
    );
}

#[test]
fn a_central_one_metre_blocker_survives_the_default_area_projection() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for shape in [Shape::Rect(Vec2::splat(0.2)), Shape::Disc(0.1)] {
        let scene = Scene {
            shape,
            casts_shadows: true,
            blocker: None,
            filter: ShadowFilter::Hard,
            layered: true,
            yaw: 0.0,
            power: 4000.0,
        };
        let lit = area_pixel(&gpu, 1, 1.0, NO_EXTRA, scene);
        let shadow = area_pixel(
            &gpu,
            1,
            1.0,
            NO_EXTRA,
            Scene {
                blocker: Some((4.0, 1.0)),
                ..scene
            },
        );
        assert!(
            lit[1] >= shadow[1].saturating_add(64),
            "default resolution central {shape:?}: lit={lit:?}, shadow={shadow:?}"
        );
    }
}

#[test]
fn area_receivers_at_89_degrees_are_shadowed_across_the_full_hemisphere() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [FORWARD, NO_EXTRA] {
        for shape in [Shape::Rect(Vec2::splat(0.2)), Shape::Disc(0.1)] {
            let scene = Scene {
                shape,
                casts_shadows: true,
                blocker: None,
                filter: ShadowFilter::Hard,
                layered: true,
                yaw: 89.0_f32.to_radians(),
                power: 40_000.0,
            };
            let lit = area_pixel(&gpu, 1, 1.0, extra, scene);
            let shadow = area_pixel(
                &gpu,
                1,
                1.0,
                extra,
                Scene {
                    blocker: Some((4.0, 2.0)),
                    ..scene
                },
            );
            let unshadowed = area_pixel(
                &gpu,
                1,
                1.0,
                extra,
                Scene {
                    casts_shadows: false,
                    blocker: Some((4.0, 2.0)),
                    ..scene
                },
            );
            assert!(lit[1] >= 64, "grazing emission must remain visible: {lit:?}");
            assert!(
                lit[1] >= shadow[1].saturating_add(64),
                "full-hemisphere cube shadows cover 89 deg {shape:?}: lit={lit:?}, shadow={shadow:?}"
            );
            assert!(
                lit.iter().zip(unshadowed).all(|(a, b)| a.abs_diff(b) <= 4),
                "disabling shadows restores 89 deg radiance {shape:?}: lit={lit:?}, unshadowed={unshadowed:?}"
            );
        }
    }
}

// Aim a fixture so the middle pixel's normal-biased shadow lookup sits at
// `angle` radians from the area emitter's forward normal.
fn yaw_for_sample_angle(angle: f32) -> f32 {
    let pixel_offset = 12.0 * (std::f32::consts::PI / 6.0).tan() / SIZE as f32;
    let receiver = Vec3::new(
        8.0 + pixel_offset,
        -pixel_offset,
        -8.0 + ShadowConfig::default().normal_bias,
    );
    let horizontal = Vec2::new(receiver.x, receiver.z).length();
    let offset = (angle.cos() * receiver.length() / horizontal).clamp(-1.0, 1.0).acos();
    receiver.x.atan2(receiver.z) + offset - 3.0 * std::f32::consts::FRAC_PI_4
}

#[test]
fn area_filter_taps_behind_emitter_plane_leave_average_and_weight() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // 89.5 deg keeps dot(n, light_normal) = 0.0087 > 0 while smaller than the
    // 256-texel cube PCF radius (4 / 256 = 0.0156), so PCF and PCSS filter taps
    // cross behind the emitter plane.
    let grazing_yaw = yaw_for_sample_angle(89.5_f32.to_radians());
    {
        let rot = Quat::from_rotation_y(3.0 * std::f32::consts::FRAC_PI_4 + grazing_yaw);
        let light_normal = rot * Vec3::Z;
        let pixel_offset = 12.0 * (std::f32::consts::PI / 6.0).tan() / SIZE as f32;
        let n = Vec3::new(
            8.0 + pixel_offset,
            -pixel_offset,
            -8.0 + ShadowConfig::default().normal_bias,
        )
        .normalize();
        let tangent = Vec3::Y.cross(n).normalize();
        let bitangent = n.cross(tangent);
        let pcf_radius = 4.0 / 256.0_f32;
        let disk = [
            (-0.9420_f32, -0.3991_f32),
            (0.9456, -0.7689),
            (-0.0942, -0.9294),
            (0.3450, 0.2939),
            (-0.9159, 0.4577),
            (-0.8154, -0.8791),
            (-0.3828, 0.2768),
            (0.9748, 0.7565),
            (0.4432, -0.9751),
            (0.5374, -0.4737),
            (-0.2650, -0.4189),
            (0.7919, 0.1909),
            (-0.2419, 0.9971),
            (-0.8141, 0.9144),
            (0.1998, 0.7864),
            (0.1438, -0.1410),
        ];
        let behind = disk
            .iter()
            .filter(|&&(x, y)| (n + tangent * (x * pcf_radius) + bitangent * (y * pcf_radius)).dot(light_normal) <= 0.0)
            .count();
        assert!(
            behind > 0 && behind < disk.len(),
            "fixture must span both sides of the emitter plane: behind={behind}"
        );
    }
    for extra in [FORWARD, NO_EXTRA] {
        for shape in [Shape::Rect(Vec2::new(0.2, 2.0)), Shape::Disc(0.2)] {
            for filter in [ShadowFilter::Pcf, ShadowFilter::Pcss] {
                let base = Scene {
                    shape,
                    casts_shadows: true,
                    blocker: None,
                    filter,
                    layered: false,
                    yaw: grazing_yaw,
                    power: 80_000.0,
                };
                let unshadowed = area_pixel(
                    &gpu,
                    1,
                    1.0,
                    extra,
                    Scene {
                        casts_shadows: false,
                        ..base
                    },
                );
                let lit = area_pixel(&gpu, 1, 1.0, extra, base);
                assert!(
                    unshadowed[1] >= 48,
                    "grazing receiver must stay brightly lit {shape:?}: {unshadowed:?}"
                );
                assert!(
                    lit.iter().zip(unshadowed).all(|(a, b)| a.abs_diff(b) <= 4),
                    "behind-plane taps must not darken an unblocked receiver {shape:?} {filter:?}: \
                     lit={lit:?}, unshadowed={unshadowed:?}"
                );

                let blocked = Scene {
                    blocker: Some((4.0, 6.0)),
                    ..base
                };
                let hard = area_pixel(
                    &gpu,
                    1,
                    1.0,
                    extra,
                    Scene {
                        filter: ShadowFilter::Hard,
                        ..blocked
                    },
                );
                let filtered = area_pixel(&gpu, 1, 1.0, extra, blocked);
                assert!(
                    unshadowed[1] >= hard[1].saturating_add(48),
                    "blocker must shadow the grazing receiver {shape:?}: unshadowed={unshadowed:?}, hard={hard:?}"
                );
                assert!(
                    filtered.iter().zip(hard).all(|(a, b)| a.abs_diff(b) <= 4),
                    "behind-plane taps must not leak light into a blocked receiver {shape:?} {filter:?}: \
                     hard={hard:?}, filtered={filtered:?}"
                );
            }
        }
    }
}

fn area_frame(gpu: &GpuDevice, extra: Extra, scene: Scene) -> Vec<u8> {
    let (mut app, target, camera, _) = world_space_app(gpu, 1, white(), extra);
    face_view(&mut app, camera, 12.0);
    app.world.resource_mut::<ShadowConfig>().filter = scene.filter;
    if scene.layered {
        app.world.resource_mut::<ShadowDepthPipelineRes>().point_cube_pipeline = None;
    }
    area_light(&mut app, scene);
    if let Some((distance, size)) = scene.blocker {
        shadow_occluder(&mut app, FACE + Vec3::new(-distance, 0.0, distance), size);
    }
    render(&mut app, &target, gpu)
}

#[test]
fn area_multiview_and_single_layer_fallback_produce_identical_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for extra in [FORWARD, NO_EXTRA] {
        for shape in [Shape::Rect(Vec2::new(2.0, 0.4)), Shape::Disc(0.5)] {
            for filter in [ShadowFilter::Hard, ShadowFilter::Pcf, ShadowFilter::Pcss] {
                for blocker in [None, Some((4.0, 2.0))] {
                    let base = Scene {
                        shape,
                        casts_shadows: true,
                        blocker,
                        filter,
                        layered: false,
                        yaw: 0.0,
                        power: 4000.0,
                    };
                    let multiview = area_frame(&gpu, extra, base);
                    let single_layer = area_frame(&gpu, extra, Scene { layered: true, ..base });
                    assert_eq!(
                        multiview, single_layer,
                        "multiview and single-layer fallback must match pixel-for-pixel: \
                         {shape:?} {filter:?} blocker={blocker:?}"
                    );
                }
            }
        }
    }
}

fn cube_layer_depths(app: &acacia_app::App, gpu: &GpuDevice, cube_index: u32, face_index: u32) -> Vec<f32> {
    use acacia_gpu::api::{
        BindGroupDescriptor, BindGroupEntry, BindingResource, CommandEncoderDescriptor, ComputePassDescriptor,
        ComputePipelineDescriptor, PipelineLayoutDescriptor, ShaderModuleDescriptor,
    };
    use acacia_rhi::{
        BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor,
        BufferUsages, ShaderStages, TextureSampleType, TextureViewDescriptor, TextureViewDimension,
    };
    use acacia_shader::{ShaderVariantSet, VariantKey};
    use acacia_shader_aot::build_shader_library;

    const ID: &str = "area_shadow_cube_layer_readback";
    const SHADERS: &[ShaderVariantSet] = &[ShaderVariantSet {
        name: ID,
        root_path: "shaders/tests/area_shadow_cube_layer_readback.wgsl",
        root_source: "
@group(0) @binding(0) var src: texture_depth_2d;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;
@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dim = textureDimensions(src);
    if gid.x >= dim.x || gid.y >= dim.y { return; }
    dst[gid.y * dim.x + gid.x] = textureLoad(src, vec2<i32>(gid.xy), 0);
}",
        includes: &[],
        define_sets: &[&[]],
    }];

    let config = app.world.resource::<ShadowConfig>().clone();
    let res = acacia_material::shadow_feature::point_cube_resolution(&config);
    let mut output = acacia_render::engine::RhiRenderGraph::new(SIZE, SIZE);
    acacia_render::engine::run_feature_passes(
        &acacia_material::shadow_feature::AcaciaShadowFeature,
        &mut output,
        &app.world,
    );
    let handle = output
        .imported_texture("shadow_point_cubes")
        .expect("shadow_point_cubes imported");
    let textures = app.world.resource::<acacia_gpu::TextureStore>();
    let texture = textures.texture(handle).unwrap();
    let layer = cube_index * acacia_light3d::shadow::POINT_SHADOW_FACE_COUNT + face_index;
    let view = texture.create_view(&TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2),
        base_array_layer: layer,
        array_layer_count: Some(1),
        mip_level_count: Some(1),
        ..Default::default()
    });
    let texel_count = (res * res) as usize;
    let byte_size = (texel_count * 4) as u64;
    let out_buf = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "cube_layer_depth_out",
            byte_size,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        ))
        .unwrap();
    let read_buf = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "cube_layer_depth_read",
            byte_size,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let shaders = build_shader_library(&[(ID, SHADERS)], &[acacia_shader_test_support::shader_backend(gpu)]).unwrap();
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some(ID),
            package: shaders
                .package(&VariantKey::new(ID, std::collections::BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let bgl = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor::new(vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Depth,
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ]))
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(ID),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some(ID),
            layout: Some(&layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        })
        .unwrap();
    let bg = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("cube_layer_depth_copy_bg"),
            layout: &bgl,
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: out_buf.as_entire_binding(),
                },
            ],
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("cube_layer_depth_copy"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("cube_layer_depth_copy"),
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.dispatch_workgroups(res.div_ceil(8), res.div_ceil(8), 1);
    }
    encoder.copy_buffer_to_buffer(&out_buf, 0, &read_buf, 0, byte_size);
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut values = Vec::with_capacity(texel_count);
    pollster::block_on(
        gpu.map_buffer(&read_buf, 0..byte_size, Some(submission), |bytes: &[u8]| {
            values.extend(bytes.as_chunks::<4>().0.iter().map(|v| f32::from_le_bytes(*v)));
        }),
    )
    .unwrap();
    values
}

#[test]
fn turning_area_light_draws_newly_active_face_and_clears_inactive_face() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let light_pos = FACE + Vec3::new(0.0, 0.0, 6.0);
    for layered in [false, true] {
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
        face_view(&mut app, camera, 12.0);
        app.world.resource_mut::<ShadowConfig>().filter = ShadowFilter::Hard;
        if layered {
            app.world.resource_mut::<ShadowDepthPipelineRes>().point_cube_pipeline = None;
        }
        // Frame 1: emitter points +Z (faces +X,-X,+Y,-Y,+Z active; -Z face 5 inactive).
        // Blocker on +Z writes depth into face 4; blocker on -Z lies between light and FACE.
        let light = app.world.spawn();
        app.world.add_component(
            light,
            RectLight::default()
                .with_intensity(4000.0)
                .unwrap()
                .with_size(Vector2::splat(0.4))
                .unwrap()
                .with_casts_shadows(true),
        );
        app.world.add_component(
            light,
            acacia_ecs::Transform3D::identity()
                .with_local_position(light_pos.to_script())
                .with_local_rotation(Quaternion::IDENTITY)
                .to_world(),
        );
        // ShadowsOnly keeps the camera's sightline to FACE clear while casting
        // into +Z (layer 4) on frame 1 and -Z (layer 5) on frame 2.
        for offset in [Vec3::new(0.0, 0.0, 3.0), Vec3::new(0.0, 0.0, -3.0)] {
            let blocker = shadow_occluder(&mut app, light_pos + offset, 2.5);
            app.world
                .get_component_mut::<acacia_render3d::MeshRenderer>(blocker)
                .unwrap()
                .set_shadow_casting_mode(acacia_core::ShadowCastingMode::ShadowsOnly);
        }

        render(&mut app, &target, &gpu);
        let pos_z_frame1 = cube_layer_depths(&app, &gpu, 0, 4);
        let neg_z_frame1 = cube_layer_depths(&app, &gpu, 0, 5);
        assert!(
            pos_z_frame1.iter().any(|&d| d < 1.0),
            "layered={layered}: active +Z face must write blocker depth on frame 1"
        );
        assert!(
            neg_z_frame1.iter().all(|&d| d == 1.0),
            "layered={layered}: inactive -Z face must be cleared to 1.0 on frame 1"
        );

        // Frame 2: turn 180 deg to point -Z toward FACE (-Z face 5 becomes active; +Z face 4 becomes inactive).
        *app.world.get_component_mut::<WorldTransform3D>(light).unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position(light_pos.to_script())
            .with_local_rotation(Quat::from_rotation_y(std::f32::consts::PI).to_script())
            .to_world();
        let shadowed = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        let pos_z_frame2 = cube_layer_depths(&app, &gpu, 0, 4);
        let neg_z_frame2 = cube_layer_depths(&app, &gpu, 0, 5);
        assert!(
            pos_z_frame2.iter().all(|&d| d == 1.0),
            "layered={layered}: newly inactive +Z face must be cleared with no stale depth"
        );
        assert!(
            neg_z_frame2.iter().any(|&d| d < 1.0),
            "layered={layered}: newly active -Z face must draw blocker depth on frame 2"
        );

        // Confirm the newly active -Z face actually shadows FACE compared to shadows disabled.
        app.world
            .get_component_mut::<RectLight>(light)
            .unwrap()
            .set_casts_shadows(false);
        let lit = pixel(&render(&mut app, &target, &gpu), SIZE / 2);
        assert!(
            lit[1] >= shadowed[1].saturating_add(64),
            "layered={layered}: turned light must shadow receiver through newly active -Z face: \
             lit={lit:?}, shadowed={shadowed:?}"
        );

        // Frame 3: re-enable shadows and turn back to +Z; -Z must clear back to 1.0.
        app.world
            .get_component_mut::<RectLight>(light)
            .unwrap()
            .set_casts_shadows(true);
        *app.world.get_component_mut::<WorldTransform3D>(light).unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position(light_pos.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .to_world();
        render(&mut app, &target, &gpu);
        let pos_z_frame3 = cube_layer_depths(&app, &gpu, 0, 4);
        let neg_z_frame3 = cube_layer_depths(&app, &gpu, 0, 5);
        assert!(
            pos_z_frame3.iter().any(|&d| d < 1.0),
            "layered={layered}: reactivated +Z face must redraw blocker depth on frame 3"
        );
        assert!(
            neg_z_frame3.iter().all(|&d| d == 1.0),
            "layered={layered}: deactivated -Z face must clear back to 1.0 on frame 3"
        );
    }
}
