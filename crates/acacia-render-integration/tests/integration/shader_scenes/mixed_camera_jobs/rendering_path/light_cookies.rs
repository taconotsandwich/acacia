//! Real-GPU pixel tests for 3D light cookies, IES profiles, directional
//! cloud-shadow + cookie coexistence, and dynamic change-stamp re-copies.

use std::f32::consts::{FRAC_PI_2, PI};

use acacia_app::App;
use acacia_core::TextureRef;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_gpu::api::{BufferInitDescriptor, TexelCopyTextureInfo};
use acacia_gpu::{GpuDevice, RenderTextureRegistry, RuntimeTextureRegistry, TextureFormat};
use acacia_light3d::engine::{IES_THETA_SAMPLES, IesSymmetry, IesTable, encode_ies_rgba8};
use acacia_light3d::{
    AtmosphereLight, CloudShadowSun, CloudShadowView, DirectionalLight3D, GpuCloudShadow, PointLight3D, RectLight,
    SpotLight3D,
};
use acacia_material::LightCookies3D;
use acacia_render::engine::blit_texture_to_render_texture;
use acacia_rhi::{
    BufferDataLayout, BufferUsages, Extent3d, GraphicsLimits, MemoryIntent, Origin3d, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat as RhiTextureFormat, TextureUsages, TextureViewDescriptor,
};
use glam::{Quat, Vec2, Vec3};

use super::super::{NO_EXTRA, SIZE, render, world_space_app};
use super::{FACE, FORWARD, face_view, white};

fn pixel_at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

fn create_runtime_rgba8(app: &mut App, width: u32, height: u32, format: TextureFormat, pixels: &[u8]) -> TextureRef {
    let mut reg = app.world.resource_mut::<RuntimeTextureRegistry>();
    let handle = reg.create(width, height, format, &GraphicsLimits::default()).unwrap();
    assert!(reg.set_pixels(handle, pixels));
    texture_ref_from_parts(TextureRefParts::Runtime(handle.value()))
}

fn solid_rgba8(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        out.extend_from_slice(&rgba);
    }
    out
}

fn split_x_rgba8(width: u32, height: u32, left: [u8; 4], right: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for _y in 0..height {
        for x in 0..width {
            out.extend_from_slice(if x < width / 2 { &left } else { &right });
        }
    }
    out
}

fn split_y_rgba8(width: u32, height: u32, top: [u8; 4], bottom: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let color = if y < height / 2 { top } else { bottom };
        for _x in 0..width {
            out.extend_from_slice(&color);
        }
    }
    out
}

fn beam_ies_texture(app: &mut App, theta_max_deg: f32) -> TextureRef {
    let table = IesTable {
        theta_samples: IES_THETA_SAMPLES,
        phi_samples: 1,
        theta_min_deg: 0.0,
        theta_max_deg,
        phi_min_deg: 0.0,
        phi_max_deg: 0.0,
        symmetry: IesSymmetry::Axial,
        values: vec![1.0; IES_THETA_SAMPLES as usize],
    };
    let (w, h, rgba) = encode_ies_rgba8(&table).unwrap();
    create_runtime_rgba8(app, w, h, TextureFormat::Rgba8Unorm, &rgba)
}

fn install_uniform_cloud_shadow(app: &mut App, gpu: &GpuDevice, optical_depth: f32) {
    let tex = gpu
        .create_texture(&TextureDescriptor {
            label: Some("test_cloud_shadow_3d".into()),
            size: Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D3,
            format: RhiTextureFormat::R16Float,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: Vec::new(),
            memory: MemoryIntent::GpuOnly,
        })
        .unwrap();
    let texel = half::f16::from_f32(optical_depth).to_le_bytes();
    let mut data = Vec::with_capacity(8 * 2);
    for _ in 0..8 {
        data.extend_from_slice(&texel);
    }
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &data,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(2),
        },
        Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 2,
        },
    )
    .unwrap();
    let view = tex.create_view(&TextureViewDescriptor::default());
    let params = GpuCloudShadow {
        world_min: [-64.0, -64.0, -64.0, 0.0],
        world_scale: [1.0 / 128.0, 1.0 / 128.0, 1.0 / 128.0, 0.0],
        tile: [0, 0, 0, 2],
        state: [1, 0, 2, 0],
    };
    let parameters = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some("test_cloud_shadow_params"),
            contents: bytemuck::bytes_of(&params),
            usage: BufferUsages::UNIFORM,
        })
        .unwrap();
    app.world.insert_resource(CloudShadowView { view, parameters });
}

#[test]
fn directional_cookie_projects_and_scales_with_cookie_size_on_deferred_and_forward() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let split = split_x_rgba8(8, 8, [255, 0, 0, 255], [0, 0, 255, 255]);
    for extra in [NO_EXTRA, FORWARD] {
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
        face_view(&mut app, camera, 12.0);
        let cookie = create_runtime_rgba8(&mut app, 8, 8, TextureFormat::Rgba8UnormSrgb, &split);

        let sun = app.world.spawn();
        app.world.add_component(
            sun,
            DirectionalLight3D::default()
                .with_intensity(4.0)
                .unwrap()
                .with_casts_shadows(false)
                .with_cookie(cookie)
                .with_cookie_size(Vec2::new(16.0, 16.0))
                .unwrap(),
        );
        app.world.add_component(
            sun,
            acacia_ecs::Transform3D::identity()
                .with_local_position(FACE)
                .with_local_rotation(Quat::from_rotation_y(PI))
                .to_world(),
        );

        let pixels = render(&mut app, &target, &gpu);
        let left = pixel_at(&pixels, SIZE / 4, SIZE / 2);
        let right = pixel_at(&pixels, 3 * SIZE / 4, SIZE / 2);
        assert!(
            left[2] >= left[0].saturating_add(40) && right[0] >= right[2].saturating_add(40),
            "expected split blue/red directional cookie projection, got left={left:?} right={right:?}"
        );

        // Shrinking cookie_size tiles the projection so the sampled point at right flips to blue.
        app.world
            .get_component_mut::<DirectionalLight3D>(sun)
            .unwrap()
            .set_cookie_size(Vec2::new(4.0, 4.0))
            .unwrap();
        let tiled = render(&mut app, &target, &gpu);
        let right_tiled = pixel_at(&tiled, 3 * SIZE / 4, SIZE / 2);
        assert!(
            right_tiled[2] >= right_tiled[0].saturating_add(40),
            "cookie_size scaling must tile projection, got right_tiled={right_tiled:?}"
        );
    }
}

#[test]
fn spot_cookie_projects_color_pattern_across_its_cone() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    let split = split_x_rgba8(8, 8, [255, 0, 0, 255], [0, 0, 255, 255]);
    let cookie = create_runtime_rgba8(&mut app, 8, 8, TextureFormat::Rgba8UnormSrgb, &split);

    let spot = app.world.spawn();
    app.world.add_component(
        spot,
        SpotLight3D::default()
            .with_intensity(4_000.0)
            .unwrap()
            .with_range(30.0)
            .unwrap()
            .with_outer_angle(0.75)
            .unwrap()
            .with_inner_angle(0.65)
            .unwrap()
            .with_casts_shadows(false)
            .with_cookie(cookie),
    );
    app.world.add_component(
        spot,
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE + Vec3::new(0.0, 0.0, 8.0))
            .with_local_rotation(Quat::from_rotation_y(PI))
            .to_world(),
    );

    let pixels = render(&mut app, &target, &gpu);
    let left = pixel_at(&pixels, SIZE / 4, SIZE / 2);
    let right = pixel_at(&pixels, 3 * SIZE / 4, SIZE / 2);
    assert!(
        left[2] >= left[0].saturating_add(40) && right[0] >= right[2].saturating_add(40),
        "expected split blue/red spot cookie projection, got left={left:?} right={right:?}"
    );
}

#[test]
fn point_equirectangular_cookie_projects_across_hemispheres() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    let split = split_y_rgba8(8, 8, [255, 0, 0, 255], [0, 255, 0, 255]);
    let cookie = create_runtime_rgba8(&mut app, 8, 8, TextureFormat::Rgba8UnormSrgb, &split);

    let point = app.world.spawn();
    app.world.add_component(
        point,
        PointLight3D::default()
            .with_intensity(4_000.0)
            .unwrap()
            .with_range(30.0)
            .unwrap()
            .with_casts_shadows(false)
            .with_cookie(cookie),
    );
    app.world.add_component(
        point,
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE + Vec3::new(0.0, 0.0, 4.0))
            .to_world(),
    );

    let pixels = render(&mut app, &target, &gpu);
    let top = pixel_at(&pixels, SIZE / 2, SIZE / 4);
    let bottom = pixel_at(&pixels, SIZE / 2, 3 * SIZE / 4);
    assert!(
        top[0] >= top[1].saturating_add(40) && bottom[1] >= bottom[0].saturating_add(40),
        "expected upper red / lower green equirectangular cookie, got top={top:?} bottom={bottom:?}"
    );
}

#[test]
fn rect_light_cookie_tints_and_masks_emission() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    let red = create_runtime_rgba8(
        &mut app,
        4,
        4,
        TextureFormat::Rgba8UnormSrgb,
        &solid_rgba8(4, 4, [255, 0, 0, 255]),
    );
    let masked = create_runtime_rgba8(
        &mut app,
        4,
        4,
        TextureFormat::Rgba8UnormSrgb,
        &solid_rgba8(4, 4, [255, 255, 255, 0]),
    );

    let rect = app.world.spawn();
    app.world.add_component(
        rect,
        RectLight::default()
            .with_intensity(4_000.0)
            .unwrap()
            .with_size(Vec2::new(2.0, 2.0))
            .unwrap()
            .with_casts_shadows(false)
            .with_cookie(red),
    );
    app.world.add_component(
        rect,
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE + Vec3::new(0.0, 0.0, 4.0))
            .with_local_rotation(Quat::from_rotation_y(PI))
            .to_world(),
    );

    let red_px = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(
        red_px[0] >= red_px[1].saturating_add(40) && red_px[0] >= red_px[2].saturating_add(40),
        "expected red-tinted rect light cookie, got {red_px:?}"
    );

    app.world
        .get_component_mut::<RectLight>(rect)
        .unwrap()
        .set_cookie(masked);
    let dark_px = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(
        dark_px[0] <= 5 && dark_px[1] <= 5 && dark_px[2] <= 5,
        "zero-alpha rect cookie must mask emission to black, got {dark_px:?}"
    );
}

#[test]
fn ies_profiles_orient_point_along_neg_y_and_spot_along_pos_z() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    // PointLight3D: theta = 0 along local -Y.
    let aim_neg_y_at_face = Quat::from_rotation_x(FRAC_PI_2);
    assert!((aim_neg_y_at_face * Vec3::NEG_Y - Vec3::NEG_Z).length() < 1e-5);
    let aim_neg_y_away = Quat::from_rotation_x(-FRAC_PI_2);

    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    let ies_point = beam_ies_texture(&mut app, 25.0);
    let point = app.world.spawn();
    app.world.add_component(
        point,
        PointLight3D::default()
            .with_intensity(4_000.0)
            .unwrap()
            .with_range(30.0)
            .unwrap()
            .with_casts_shadows(false)
            .with_ies_profile(ies_point),
    );
    app.world.add_component(
        point,
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE + Vec3::new(0.0, 0.0, 4.0))
            .with_local_rotation(aim_neg_y_at_face)
            .to_world(),
    );

    let toward = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(
        toward[0] >= 80,
        "point IES local -Y aimed at receiver must illuminate it, got {toward:?}"
    );

    *app.world
        .get_component_mut::<acacia_ecs::WorldTransform3D>(point)
        .unwrap() = acacia_ecs::Transform3D::identity()
        .with_local_position(FACE + Vec3::new(0.0, 0.0, 4.0))
        .with_local_rotation(aim_neg_y_away)
        .to_world();
    let away = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(
        away[0] <= 5 && away[1] <= 5 && away[2] <= 5,
        "point IES local -Y aimed away must cut off past theta_max, got {away:?}"
    );

    // SpotLight3D: theta = 0 along local +Z. Wide spot cone (63 deg), tight 15 deg IES beam.
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    let ies_spot = beam_ies_texture(&mut app, 15.0);
    let spot = app.world.spawn();
    app.world.add_component(
        spot,
        SpotLight3D::default()
            .with_intensity(4_000.0)
            .unwrap()
            .with_range(30.0)
            .unwrap()
            .with_outer_angle(1.1)
            .unwrap()
            .with_inner_angle(0.95)
            .unwrap()
            .with_casts_shadows(false),
    );
    app.world.add_component(
        spot,
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE + Vec3::new(0.0, 0.0, 4.0))
            .with_local_rotation(Quat::from_rotation_y(PI))
            .to_world(),
    );

    let baseline = render(&mut app, &target, &gpu);
    let edge_unmasked = pixel_at(&baseline, SIZE - 4, SIZE / 2);
    assert!(
        edge_unmasked[0] >= 40,
        "wide spot without IES must illuminate edge pixel, got {edge_unmasked:?}"
    );

    app.world
        .get_component_mut::<SpotLight3D>(spot)
        .unwrap()
        .set_ies_profile(ies_spot);
    let with_ies = render(&mut app, &target, &gpu);
    let center_ies = pixel_at(&with_ies, SIZE / 2, SIZE / 2);
    let edge_ies = pixel_at(&with_ies, SIZE - 4, SIZE / 2);
    assert!(
        center_ies[0] >= 80 && edge_ies[0] <= 5,
        "spot IES along local +Z must keep center bright and cut off edge: center={center_ies:?} edge={edge_ies:?}"
    );
}

#[test]
fn directional_light_combines_cloud_shadow_and_cookie() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    let red = create_runtime_rgba8(
        &mut app,
        4,
        4,
        TextureFormat::Rgba8UnormSrgb,
        &solid_rgba8(4, 4, [255, 0, 0, 255]),
    );
    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_atmosphere_light(AtmosphereLight::Primary)
            .with_intensity(4.0)
            .unwrap()
            .with_casts_shadows(false)
            .with_cookie(red),
    );
    app.world.add_component(
        sun,
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE)
            .with_local_rotation(Quat::from_rotation_y(PI))
            .to_world(),
    );

    let unclouded = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(
        unclouded[0] >= 120 && unclouded[1] <= 10 && unclouded[2] <= 10,
        "cookie alone must tint sun bright red, got {unclouded:?}"
    );

    install_uniform_cloud_shadow(&mut app, &gpu, 2.0);
    app.world.insert_resource(CloudShadowSun {
        entity: sun,
        direction: Vec3::NEG_Z,
    });
    let clouded = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(
        clouded[0] >= clouded[1].saturating_add(20)
            && clouded[0] >= clouded[2].saturating_add(20)
            && unclouded[0] >= clouded[0].saturating_add(40),
        "sun must apply both cloud shadow and cookie: unclouded={unclouded:?} clouded={clouded:?}"
    );
}

#[test]
fn dynamic_runtime_and_render_texture_cookies_update_on_change_only() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);

    let runtime_handle = app
        .world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    assert!(
        app.world
            .resource_mut::<RuntimeTextureRegistry>()
            .set_pixels(runtime_handle, &solid_rgba8(4, 4, [255, 0, 0, 255]))
    );
    let runtime_ref = texture_ref_from_parts(TextureRefParts::Runtime(runtime_handle.value()));

    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_intensity(4.0)
            .unwrap()
            .with_casts_shadows(false)
            .with_cookie(runtime_ref),
    );
    app.world.add_component(
        sun,
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE)
            .with_local_rotation(Quat::from_rotation_y(PI))
            .to_world(),
    );

    let p1 = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(p1[0] >= p1[1].saturating_add(40), "frame 1 red: {p1:?}");
    assert_eq!(app.world.resource::<LightCookies3D>().atlas_stats().copy_count, 1);

    // Idle frame: no re-copy.
    let p2 = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert_eq!(p2, p1);
    assert_eq!(app.world.resource::<LightCookies3D>().atlas_stats().copy_count, 1);

    // Mutate runtime texture -> re-copies once and turns green.
    assert!(
        app.world
            .resource_mut::<RuntimeTextureRegistry>()
            .set_pixels(runtime_handle, &solid_rgba8(4, 4, [0, 255, 0, 255]))
    );
    let p3 = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(p3[1] >= p3[0].saturating_add(40), "frame 3 green: {p3:?}");
    assert_eq!(app.world.resource::<LightCookies3D>().atlas_stats().copy_count, 2);

    // Switch to a RenderTexture cookie blitted via blit_texture_to_render_texture.
    let rt_handle = app
        .world
        .resource_mut::<RenderTextureRegistry>()
        .create(8, 8, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let red_src = create_runtime_rgba8(
        &mut app,
        4,
        4,
        TextureFormat::Rgba8UnormSrgb,
        &solid_rgba8(4, 4, [255, 0, 0, 255]),
    );
    let blue_src = create_runtime_rgba8(
        &mut app,
        4,
        4,
        TextureFormat::Rgba8UnormSrgb,
        &solid_rgba8(4, 4, [0, 0, 255, 255]),
    );
    blit_texture_to_render_texture(&mut app.world, red_src, rt_handle).unwrap();
    app.world
        .get_component_mut::<DirectionalLight3D>(sun)
        .unwrap()
        .set_cookie(texture_ref_from_parts(TextureRefParts::Render(rt_handle.value())));

    let rt_red = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(rt_red[0] >= rt_red[2].saturating_add(40), "RT red: {rt_red:?}");
    let copies_after_rt_red = app.world.resource::<LightCookies3D>().atlas_stats().copy_count;

    // Idle frame with unchanged render texture -> zero re-copy.
    let _ = render(&mut app, &target, &gpu);
    assert_eq!(
        app.world.resource::<LightCookies3D>().atlas_stats().copy_count,
        copies_after_rt_red
    );

    // Blit blue into render texture -> marks written, re-copies once, turns blue.
    blit_texture_to_render_texture(&mut app.world, blue_src, rt_handle).unwrap();
    let rt_blue = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(rt_blue[2] >= rt_blue[0].saturating_add(40), "RT blue: {rt_blue:?}");
    assert_eq!(
        app.world.resource::<LightCookies3D>().atlas_stats().copy_count,
        copies_after_rt_red + 1
    );
}
