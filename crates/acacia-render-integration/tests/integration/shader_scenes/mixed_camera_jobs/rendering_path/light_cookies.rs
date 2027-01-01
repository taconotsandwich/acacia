//! Real-GPU pixel tests for 3D light cookies, IES profiles, directional
//! cloud-shadow + cookie coexistence, and dynamic change-stamp re-copies.

use acacia_core::{TextureRef, Vector2};
use std::f32::consts::{FRAC_PI_2, PI};

use acacia_app::App;
use acacia_core::engine::{TextureRefParts, ToScript, texture_ref_from_parts};
use acacia_gpu::api::{BufferInitDescriptor, TexelCopyTextureInfo};
use acacia_gpu::{GpuDevice, RuntimeRenderTextureRegistry, RuntimeTextureRegistry, TextureFormat};
use acacia_light3d::engine::{IES_THETA_SAMPLES, IesSymmetry, IesTable, encode_ies_rgba8};
use acacia_light3d::{
    AtmosphereLight, CloudShadowSun, CloudShadowView, DirectionalLight3D, GpuCloudShadow, PointLight3D, RectLight,
    SpotLight3D,
};
use acacia_material::LightCookies3D;
use acacia_render::engine::blit_texture_to_runtime_render_texture;
use acacia_rhi::{
    BufferDataLayout, BufferUsages, Extent3d, GraphicsLimits, MemoryIntent, Origin3d, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat as RhiTextureFormat, TextureUsages, TextureViewDescriptor,
};
use glam::{Quat, Vec3};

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
    texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()))
}

fn solid_rgba8(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        out.extend_from_slice(&rgba);
    }
    out
}

fn quadrants_rgba8(
    width: u32,
    height: u32,
    top_left: [u8; 4],
    top_right: [u8; 4],
    bottom_left: [u8; 4],
    bottom_right: [u8; 4],
) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let top = y < height / 2;
        for x in 0..width {
            let left = x < width / 2;
            let color = match (top, left) {
                (true, true) => top_left,
                (true, false) => top_right,
                (false, true) => bottom_left,
                (false, false) => bottom_right,
            };
            out.extend_from_slice(&color);
        }
    }
    out
}

fn assert_red(px: [u8; 4], label: &str) {
    assert!(
        px[0] >= px[1].saturating_add(40) && px[0] >= px[2].saturating_add(40),
        "{label}: expected red, got {px:?}"
    );
}

fn assert_green(px: [u8; 4], label: &str) {
    assert!(
        px[1] >= px[0].saturating_add(40) && px[1] >= px[2].saturating_add(40),
        "{label}: expected green, got {px:?}"
    );
}

fn assert_blue(px: [u8; 4], label: &str) {
    assert!(
        px[2] >= px[0].saturating_add(40) && px[2] >= px[1].saturating_add(40),
        "{label}: expected blue, got {px:?}"
    );
}

fn assert_yellow(px: [u8; 4], label: &str) {
    assert!(
        px[0] >= px[2].saturating_add(40) && px[1] >= px[2].saturating_add(40),
        "{label}: expected yellow, got {px:?}"
    );
}

fn assert_cyan(px: [u8; 4], label: &str) {
    assert!(
        px[1] >= px[0].saturating_add(40) && px[2] >= px[0].saturating_add(40),
        "{label}: expected cyan, got {px:?}"
    );
}

fn assert_magenta(px: [u8; 4], label: &str) {
    assert!(
        px[0] >= px[1].saturating_add(40) && px[2] >= px[1].saturating_add(40),
        "{label}: expected magenta, got {px:?}"
    );
}

fn assert_quadrants(pixels: &[u8], label: &str) {
    assert_red(pixel_at(pixels, SIZE / 4, SIZE / 4), &format!("{label} top-left"));
    assert_green(pixel_at(pixels, 3 * SIZE / 4, SIZE / 4), &format!("{label} top-right"));
    assert_blue(
        pixel_at(pixels, SIZE / 4, 3 * SIZE / 4),
        &format!("{label} bottom-left"),
    );
    assert_yellow(
        pixel_at(pixels, 3 * SIZE / 4, 3 * SIZE / 4),
        &format!("{label} bottom-right"),
    );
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
fn directional_cookie_projects_unmirrored_quadrants_and_tiles_on_deferred_and_forward() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let quads = quadrants_rgba8(
        8,
        8,
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
    );
    for (name, extra) in [("deferred", NO_EXTRA), ("forward", FORWARD)] {
        let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), extra);
        face_view(&mut app, camera, 12.0);
        let cookie = create_runtime_rgba8(&mut app, 8, 8, TextureFormat::Rgba8UnormSrgb, &quads);

        let sun = app.world.spawn();
        app.world.add_component(
            sun,
            DirectionalLight3D::default()
                .with_intensity(4.0)
                .unwrap()
                .with_casts_shadows(false)
                .with_cookie(cookie)
                .with_cookie_size(Vector2::new(16.0, 16.0))
                .unwrap(),
        );
        app.world.add_component(
            sun,
            acacia_ecs::Transform3D::identity()
                .with_local_position(FACE.to_script())
                .with_local_rotation(Quat::from_rotation_y(PI).to_script())
                .to_world(),
        );

        let pixels = render(&mut app, &target, &gpu);
        assert_quadrants(&pixels, &format!("directional {name}"));

        // Shrinking cookie_size tiles the projection so the top-right quadrant
        // wraps from green onto the top-left red half of the tile.
        app.world
            .get_component_mut::<DirectionalLight3D>(sun)
            .unwrap()
            .set_cookie_size(Vector2::new(4.0, 16.0))
            .unwrap();
        let tiled = render(&mut app, &target, &gpu);
        assert_red(
            pixel_at(&tiled, 3 * SIZE / 4, SIZE / 4),
            &format!("directional {name} tiled top-right"),
        );
    }
}

#[test]
fn spot_cookie_projects_unmirrored_quadrants_across_its_cone() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    let quads = quadrants_rgba8(
        8,
        8,
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
    );
    let cookie = create_runtime_rgba8(&mut app, 8, 8, TextureFormat::Rgba8UnormSrgb, &quads);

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
            .with_local_position((FACE + Vec3::new(0.0, 0.0, 8.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
            .to_world(),
    );

    let pixels = render(&mut app, &target, &gpu);
    assert_quadrants(&pixels, "spot");
}

#[test]
fn point_equirectangular_cookie_maps_all_six_cardinal_directions() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);

    // 16x8 equirectangular map following u = fract(atan2(z, x) / (2*pi)),
    // v = acos(y) / pi:
    //   +Y (v=0): red, -Y (v=1): green
    //   +X (u=0): blue, +Z (u=0.25): yellow, -X (u=0.5): cyan, -Z (u=0.75): magenta
    let mut equirect = Vec::with_capacity(16 * 8 * 4);
    for y in 0..8u32 {
        for x in 0..16u32 {
            let color = if y < 2 {
                [255, 0, 0, 255]
            } else if y >= 6 {
                [0, 255, 0, 255]
            } else if !(2..14).contains(&x) {
                [0, 0, 255, 255]
            } else if x < 6 {
                [255, 255, 0, 255]
            } else if x < 10 {
                [0, 255, 255, 255]
            } else {
                [255, 0, 255, 255]
            };
            equirect.extend_from_slice(&color);
        }
    }
    let cookie = create_runtime_rgba8(&mut app, 16, 8, TextureFormat::Rgba8UnormSrgb, &equirect);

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
    let light_pos = FACE + Vec3::new(0.0, 0.0, 4.0);
    app.world.add_component(
        point,
        acacia_ecs::Transform3D::identity()
            .with_local_position(light_pos.to_script())
            .to_world(),
    );

    type CheckFn = fn([u8; 4], &str);
    let cases: [(&str, Vec3, Quat, CheckFn); 6] = [
        ("+X", Vec3::X, Quat::from_rotation_y(FRAC_PI_2), assert_blue),
        ("-X", Vec3::NEG_X, Quat::from_rotation_y(-FRAC_PI_2), assert_cyan),
        ("+Y", Vec3::Y, Quat::from_rotation_x(-FRAC_PI_2), assert_red),
        ("-Y", Vec3::NEG_Y, Quat::from_rotation_x(FRAC_PI_2), assert_green),
        ("+Z", Vec3::Z, Quat::from_rotation_y(PI), assert_yellow),
        ("-Z", Vec3::NEG_Z, Quat::IDENTITY, assert_magenta),
    ];

    for (axis_name, local_axis, rot, check) in cases {
        assert!(
            (rot * local_axis - Vec3::NEG_Z).length() < 1e-5,
            "rotation for {axis_name} must point along -Z toward FACE"
        );
        *app.world
            .get_component_mut::<acacia_ecs::WorldTransform3D>(point)
            .unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position(light_pos.to_script())
            .with_local_rotation(rot.to_script())
            .to_world();
        let center = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
        check(center, &format!("point equirect {axis_name}"));
    }
}

#[test]
fn rect_light_cookie_projects_unmirrored_quadrants_and_masks_emission() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    let quads = create_runtime_rgba8(
        &mut app,
        8,
        8,
        TextureFormat::Rgba8UnormSrgb,
        &quadrants_rgba8(
            8,
            8,
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
        ),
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
            .with_intensity(8_000.0)
            .unwrap()
            .with_size(Vector2::new(12.0, 12.0))
            .unwrap()
            .with_casts_shadows(false)
            .with_cookie(quads),
    );
    app.world.add_component(
        rect,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + Vec3::new(0.0, 0.0, 4.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
            .to_world(),
    );

    let pixels = render(&mut app, &target, &gpu);
    assert_quadrants(&pixels, "rect");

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
            .with_local_position((FACE + Vec3::new(0.0, 0.0, 4.0)).to_script())
            .with_local_rotation(aim_neg_y_at_face.to_script())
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
        .with_local_position((FACE + Vec3::new(0.0, 0.0, 4.0)).to_script())
        .with_local_rotation(aim_neg_y_away.to_script())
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
            .with_local_position((FACE + Vec3::new(0.0, 0.0, 4.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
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
            .with_local_position(FACE.to_script())
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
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
    let runtime_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(runtime_handle.value()));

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
            .with_local_position(FACE.to_script())
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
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

    // Switch to a render texture cookie blitted via blit_texture_to_runtime_render_texture.
    let rt_handle = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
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
    blit_texture_to_runtime_render_texture(&mut app.world, red_src, rt_handle).unwrap();
    app.world
        .get_component_mut::<DirectionalLight3D>(sun)
        .unwrap()
        .set_cookie(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
            rt_handle.value(),
        )));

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
    blit_texture_to_runtime_render_texture(&mut app.world, blue_src, rt_handle).unwrap();
    let rt_blue = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert!(rt_blue[2] >= rt_blue[0].saturating_add(40), "RT blue: {rt_blue:?}");
    assert_eq!(
        app.world.resource::<LightCookies3D>().atlas_stats().copy_count,
        copies_after_rt_red + 1
    );
}

#[test]
fn full_cookie_atlas_preserves_active_cookies_and_draws_overflowing_light_unmodulated() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);
    // 64x64 atlas with 1px padding fits 2x2 = 4 cookies of 31x31; the 5th overflows.
    app.world.insert_resource(LightCookies3D::with_atlas_limits(64, 64));

    let spots: [(Vec3, [u8; 4]); 4] = [
        (Vec3::new(-3.5, 3.5, 4.0), [255, 0, 0, 255]),
        (Vec3::new(3.5, 3.5, 4.0), [0, 255, 0, 255]),
        (Vec3::new(-3.5, -3.5, 4.0), [0, 0, 255, 255]),
        (Vec3::new(3.5, -3.5, 4.0), [255, 255, 0, 255]),
    ];
    for (offset, rgba) in spots {
        let cookie = create_runtime_rgba8(
            &mut app,
            31,
            31,
            TextureFormat::Rgba8UnormSrgb,
            &solid_rgba8(31, 31, rgba),
        );
        let spot = app.world.spawn();
        app.world.add_component(
            spot,
            SpotLight3D::default()
                .with_intensity(4_000.0)
                .unwrap()
                .with_range(30.0)
                .unwrap()
                .with_outer_angle(0.42)
                .unwrap()
                .with_inner_angle(0.32)
                .unwrap()
                .with_casts_shadows(false)
                .with_cookie(cookie),
        );
        app.world.add_component(
            spot,
            acacia_ecs::Transform3D::identity()
                .with_local_position((FACE + offset).to_script())
                .with_local_rotation(Quat::from_rotation_y(PI).to_script())
                .to_world(),
        );
    }

    // 5th light overflows the 64x64 atlas; its black cookie is dropped so the
    // center spot draws bright white instead of black or stealing another slot.
    let overflow_cookie = create_runtime_rgba8(
        &mut app,
        31,
        31,
        TextureFormat::Rgba8UnormSrgb,
        &solid_rgba8(31, 31, [0, 0, 0, 0]),
    );
    let overflow_spot = app.world.spawn();
    app.world.add_component(
        overflow_spot,
        SpotLight3D::default()
            .with_intensity(4_000.0)
            .unwrap()
            .with_range(30.0)
            .unwrap()
            .with_inner_angle(0.24)
            .unwrap()
            .with_outer_angle(0.32)
            .unwrap()
            .with_casts_shadows(false)
            .with_cookie(overflow_cookie),
    );
    app.world.add_component(
        overflow_spot,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + Vec3::new(0.0, 0.0, 4.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
            .to_world(),
    );

    for frame in 0..3 {
        let pixels = render(&mut app, &target, &gpu);
        assert_quadrants(&pixels, &format!("full atlas frame {frame}"));
        let center = pixel_at(&pixels, SIZE / 2, SIZE / 2);
        assert!(
            center[0] >= 80 && center[1] >= 80 && center[2] >= 80,
            "full atlas frame {frame}: overflowing light must draw unmodulated white, got {center:?}"
        );
        assert_eq!(
            app.world.resource::<LightCookies3D>().atlas_stats().repack_count,
            0,
            "full atlas must never repack active entries on frame {frame}"
        );
    }
}

#[test]
fn asymmetric_ies_profile_interpolates_across_phi_azimuths() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);

    // 5 phi rows at 0, 90, 180, 270, 360 deg: bright (1.0) at 0/360 deg,
    // dark (0.0) at 90/180/270 deg so phi = 45 deg requires bilinear
    // interpolation between rows 0 and 1 (~0.5).
    let theta_samples = 8u32;
    let phi_samples = 5u32;
    let row_values = [1.0f32, 0.0, 0.0, 0.0, 1.0];
    let mut values = Vec::with_capacity((theta_samples * phi_samples) as usize);
    for &row_val in &row_values {
        for _ in 0..theta_samples {
            values.push(row_val);
        }
    }
    let table = IesTable {
        theta_samples,
        phi_samples,
        theta_min_deg: 0.0,
        theta_max_deg: 90.0,
        phi_min_deg: 0.0,
        phi_max_deg: 360.0,
        symmetry: IesSymmetry::Full,
        values,
    };
    let (w, h, rgba) = encode_ies_rgba8(&table).unwrap();
    let ies = create_runtime_rgba8(&mut app, w, h, TextureFormat::Rgba8Unorm, &rgba);

    let spot = app.world.spawn();
    app.world.add_component(
        spot,
        SpotLight3D::default()
            .with_intensity(120.0)
            .unwrap()
            .with_range(30.0)
            .unwrap()
            .with_outer_angle(1.2)
            .unwrap()
            .with_inner_angle(1.15)
            .unwrap()
            .with_casts_shadows(false)
            .with_ies_profile(ies),
    );
    // Rotation Y by PI maps local +Z -> world -Z, local +X -> world -X (left),
    // local +Y -> world +Y (up). Spot IES computes phi = atan2(local.y, local.x).
    app.world.add_component(
        spot,
        acacia_ecs::Transform3D::identity()
            .with_local_position((FACE + Vec3::new(0.0, 0.0, 4.0)).to_script())
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
            .to_world(),
    );

    let pixels = render(&mut app, &target, &gpu);
    let r = SIZE / 4;
    let diag = ((r as f32) * std::f32::consts::FRAC_1_SQRT_2).round() as u32;
    let phi_0 = pixel_at(&pixels, SIZE / 2 - r, SIZE / 2);
    let phi_45 = pixel_at(&pixels, SIZE / 2 - diag, SIZE / 2 - diag);
    let phi_180 = pixel_at(&pixels, SIZE / 2 + r, SIZE / 2);
    assert!(
        phi_180[0] <= 5 && phi_0[0] >= 100 && phi_45[0] >= phi_180[0] + 25 && phi_0[0] >= phi_45[0] + 15,
        "expected phi=0 bright, phi=45 interpolated mid, phi=180 dark: \
         phi_0={phi_0:?} phi_45={phi_45:?} phi_180={phi_180:?}"
    );
}

#[cfg(feature = "acacia-compute")]
#[test]
fn compute_storage_write_updates_render_texture_cookie_automatically() {
    use acacia_gpu::{
        BindGroupStore, BufferStore, ComputeBufferRegistry, ComputeDispatchContext, ComputeDispatchQueue,
        ComputeDispatchSize, ComputeKernel, ComputeShaderRegistry, PendingDispatch, PipelineCache, SamplerCache,
        ShaderModuleStore, TextureStore, execute_compute_dispatches,
    };

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    const FILL_COOKIE_WGSL: &str = "
var image: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(4, 4, 1)
fn fill_red(@builtin(global_invocation_id) id: vec3<u32>) {
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(1.0, 0.0, 0.0, 1.0));
}

@compute @workgroup_size(4, 4, 1)
fn fill_green(@builtin(global_invocation_id) id: vec3<u32>) {
    textureStore(image, vec2<i32>(id.xy), vec4<f32>(0.0, 1.0, 0.0, 1.0));
}
";

    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 12.0);

    let rt_handle = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba16Float)
        .unwrap();
    let mut modules = ShaderModuleStore::new();
    let mut shaders = ComputeShaderRegistry::new();
    let shader_handle = shaders
        .load_package(
            crate::compute_kernel::compute_package(&gpu, FILL_COOKIE_WGSL),
            &gpu,
            &mut modules,
        )
        .unwrap();
    let image = shaders.input(shader_handle, "image").unwrap();
    let fill_red = shaders.kernel(shader_handle, "fill_red").unwrap();
    let fill_green = shaders.kernel(shader_handle, "fill_green").unwrap();
    assert_eq!(
        shaders.set_storage_texture_binding(shader_handle, image, Some((rt_handle, TextureFormat::Rgba16Float, 1))),
        Ok(())
    );
    let mut compute_buffers = ComputeBufferRegistry::new();

    let run_kernel = |world: &mut acacia_ecs::World,
                      shaders: &mut ComputeShaderRegistry,
                      compute_buffers: &mut ComputeBufferRegistry,
                      modules: &ShaderModuleStore,
                      kernel: ComputeKernel| {
        let mut queue = ComputeDispatchQueue::new();
        queue.push(PendingDispatch {
            shader_handle,
            kernel,
            size: ComputeDispatchSize::Groups([1, 1, 1]),
        });
        let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
        let mut buffer_store = world.remove_resource::<BufferStore>().unwrap();
        let mut texture_store = world.remove_resource::<TextureStore>().unwrap();
        let mut runtime_textures = world.remove_resource::<RuntimeTextureRegistry>().unwrap();
        let mut runtime_render_textures = world.remove_resource::<RuntimeRenderTextureRegistry>().unwrap();
        let mut pipeline_cache = world.remove_resource::<PipelineCache>().unwrap();
        let sampler_cache = world.resource::<SamplerCache>();
        let mut ctx = ComputeDispatchContext {
            gpu: &gpu,
            shader_modules: modules,
            bind_groups: &mut bind_groups,
            buffer_store: &mut buffer_store,
            texture_store: &mut texture_store,
            runtime_textures: &mut runtime_textures,
            runtime_render_textures: &mut runtime_render_textures,
            sampler_cache: &sampler_cache,
            pipeline_cache: &mut pipeline_cache,
        };
        execute_compute_dispatches(&mut queue, shaders, compute_buffers, &mut ctx).unwrap();
        drop(sampler_cache);
        world.insert_resource(bind_groups);
        world.insert_resource(buffer_store);
        world.insert_resource(texture_store);
        world.insert_resource(runtime_textures);
        world.insert_resource(runtime_render_textures);
        world.insert_resource(pipeline_cache);
    };

    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_intensity(4.0)
            .unwrap()
            .with_casts_shadows(false)
            .with_cookie(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
                rt_handle.value(),
            ))),
    );
    app.world.add_component(
        sun,
        acacia_ecs::Transform3D::identity()
            .with_local_position(FACE.to_script())
            .with_local_rotation(Quat::from_rotation_y(PI).to_script())
            .to_world(),
    );

    run_kernel(&mut app.world, &mut shaders, &mut compute_buffers, &modules, fill_red);
    let red_px = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert_red(red_px, "compute cookie red");
    let copies_after_red = app.world.resource::<LightCookies3D>().atlas_stats().copy_count;

    // Idle frame: compute did not write again -> zero re-copy.
    let _ = render(&mut app, &target, &gpu);
    assert_eq!(
        app.world.resource::<LightCookies3D>().atlas_stats().copy_count,
        copies_after_red
    );

    // Second compute dispatch writes green -> mark_written fires automatically
    // and the cookie updates on the very next frame.
    run_kernel(&mut app.world, &mut shaders, &mut compute_buffers, &modules, fill_green);
    let green_px = pixel_at(&render(&mut app, &target, &gpu), SIZE / 2, SIZE / 2);
    assert_green(green_px, "compute cookie green");
    assert_eq!(
        app.world.resource::<LightCookies3D>().atlas_stats().copy_count,
        copies_after_red + 1
    );
}
