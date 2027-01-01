//! The physical sky each view that draws one puts behind its scene, from its
//! sky-view table and the discs of the atmosphere lights, against the CPU
//! model.

use acacia_core::engine::{ToGlam, ToScript};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use acacia_app::App;
use acacia_core::{AssetId, Entity};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, TexturePool};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_material::{CameraUniformBuffer, CameraUniforms};
use acacia_render::{RenderTargetSettings, engine::RhiRenderGraph};
use acacia_render3d::EnvironmentPasses;
use acacia_rhi::Color;
use acacia_rhi::Extent3d;
use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_to_mat4;
use glam::{DMat3, DMat4, DVec2, Quat, Vec2, Vec3};

use super::sky_view::{set_output, spawn_light, sun, towards};
use super::{execute, read_table, render, worst_error};
use crate::atmosphere_luts::{AtmosphereLuts, GpuSkyView, SKY_VIEW_LUT, SKY_VIEW_SIZE, prepare_sky_view};
use crate::{Atmosphere, AtmosphereMedium, SkyCubemap};

const WIDTH: u32 = 128;
const HEIGHT: u32 = 72;
/// About half a degree a pixel, so a disc a few degrees across covers some
/// twenty pixels.
const FIELD_OF_VIEW: f32 = 40.0;
const HALF_MAX: f32 = 65504.0;
/// Pixels this close to a disc's edge, in the cosine of the angle to the
/// light, are left out: whether they fall inside turns on the last digits of
/// a direction the GPU and the CPU round differently.
const DISC_EDGE: f32 = 2.0e-5;
/// Pixels this close to the horizon, in radians of zenith angle, are held
/// apart: the table's rows crowd there, so the last digits of the angle move
/// the read across the edge between sky and ground.
const HORIZON_BAND: f32 = 0.01;
/// Both sides read the same table, so what is left is the GPU's filtering of
/// it and the half-float frame: twice the worst error measured (0.0023,
/// beside the capped sun), rounded up.
const SKY_TOLERANCE: f32 = 0.005;
/// Twice the worst error measured in the horizon band (0.0021), rounded up.
const HORIZON_TOLERANCE: f32 = 0.005;
/// Twice the worst error measured inside a disc (0.0018, the sun near the
/// ground), rounded up.
const DISC_TOLERANCE: f32 = 0.004;

/// The view's camera, drawing into half-float targets without MSAA: the
/// physical sky is drawn with it, and a view builds a sky-view table only
/// for a sky it draws.
pub(super) fn add_view(app: &mut App, gpu: &GpuDevice) {
    let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
    let mut groups = app.world.remove_resource::<BindGroupStore>().unwrap();
    let camera = CameraUniformBuffer::new(gpu, &mut buffers, &mut groups);
    app.world.insert_resource(buffers);
    app.world.insert_resource(groups);
    app.world.insert_resource(camera);
    app.world.insert_resource(RenderTargetSettings::default());
}

/// Put `camera` at `position` looking along `forward` and write its
/// uniforms; returns the inverse of its projection and its view's rotation,
/// in f64, which unprojects the view's rays exactly.
fn aim(app: &mut App, gpu: &GpuDevice, camera: Entity, position: Vec3, forward: Vec3) -> DMat4 {
    app.world.insert(
        camera,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .to_world(),
    );
    let (near, far) = (0.1, 1000.0);
    let view = look_to_mat4(position, forward, Vec3::Y);
    let projection = perspective(FIELD_OF_VIEW.to_radians(), WIDTH as f32 / HEIGHT as f32, near, far);
    let view_proj = projection * view;
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: projection.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: position.to_array(),
        near,
        far,
        frame_index: 0,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure: 1.0,
        unjittered_view_proj: view_proj.to_cols_array_2d(),
        prev_view_proj: view_proj.to_cols_array_2d(),
        jitter: [0.0; 2],
        prev_jitter: [0.0; 2],
    };
    write_camera(app, gpu, &uniforms);
    let rotation = DMat4::from_mat3(DMat3::from_mat4(view.as_dmat4()));
    (projection.as_dmat4() * rotation).inverse()
}

pub(super) fn write_camera(app: &mut App, gpu: &GpuDevice, uniforms: &CameraUniforms) {
    let mut camera = app.world.remove_resource::<CameraUniformBuffer>().unwrap();
    camera
        .write_uniforms(gpu, &app.world.resource::<BufferStore>(), uniforms)
        .unwrap();
    app.world.insert_resource(camera);
}

/// Run a frame, then the view's share of its graph after a scene that
/// leaves the depth clear, returning the frame and its sky-view table if
/// the environment drew the sky; a view it draws no sky for gets no
/// sky-view table either.
fn render_sky(app: &mut App, gpu: &GpuDevice) -> Option<(Vec<Vec3>, Vec<Vec3>)> {
    render(app, gpu);
    prepare_sky_view(&mut app.world);
    let settings = RenderTargetSettings::default();
    let mut graph = RhiRenderGraph::frame_scoped(WIDTH, HEIGHT);
    graph.set_sample_count(1);
    graph.set_color_load();
    graph.set_depth_clear(true);
    graph.add_pass("scene", |b| {
        b.write_color_with_clear("hdr", settings.hdr_format, Color::BLACK);
        b.write_depth("depth", settings.depth_format);
        b.set_execute(|_, _| {});
    });
    let passes = Arc::clone(&app.world.resource::<EnvironmentPasses>().0);
    passes.build_view(&mut graph, &app.world);
    if !passes.build_sky(&mut graph, &app.world) {
        // Nothing would read a sky-view table, which the graph refuses.
        assert_eq!(acacia_render::debug::pass_names(&graph), ["scene"]);
        graph.set_output("hdr");
        graph.compile().expect("the view's graph compiles");
        return None;
    }
    assert_eq!(
        acacia_render::debug::pass_names(&graph),
        ["scene", "atmosphere_sky_view", "sky"]
    );
    graph.keep_texture("hdr");
    graph.keep_texture(SKY_VIEW_LUT);
    execute(app, gpu, &mut graph, &mut TexturePool::new());
    let kept = graph.take_kept_textures();
    let kept = |name: &str| {
        kept.iter()
            .find(|(kept, _)| kept == name)
            .map(|&(_, handle)| handle)
            .expect("the texture is kept")
    };
    let size = Extent3d {
        width: WIDTH,
        height: HEIGHT,
        depth_or_array_layers: 1,
    };
    Some((
        read_table(app, gpu, kept("hdr"), size),
        read_table(app, gpu, kept(SKY_VIEW_LUT), SKY_VIEW_SIZE),
    ))
}

/// The direction through the centre of pixel `(x, y)`, exact, where the
/// sky's vertex shader builds it in f32 from the projection and the view's
/// rotation.
fn pixel_direction(rays: DMat4, x: u32, y: u32) -> Vec3 {
    let ndc = DVec2::new(
        (x as f64 + 0.5) / WIDTH as f64 * 2.0 - 1.0,
        1.0 - (y as f64 + 0.5) / HEIGHT as f64 * 2.0,
    );
    let near = rays.project_point3(ndc.extend(0.0));
    let far = rays.project_point3(ndc.extend(1.0));
    (far - near).normalize().as_vec3()
}

/// The zenith angle of the horizon from radius `r`, and of `direction`.
fn zenith_angles(medium: &AtmosphereMedium, r: f32, direction: Vec3) -> (f32, f32, f32) {
    let bottom = medium.bottom_radius;
    let ground = (((r - bottom) * (r + bottom)).max(0.0).sqrt() / r).acos().max(1e-6);
    (PI - ground, ground, direction.y.clamp(-1.0, 1.0).acos())
}

/// Where the sky-view table holds `direction` from radius `r`, as the sky
/// shader finds it: the longitude unwrapped, the zenith angle's row at
/// texel centres.
fn sky_view_uv(medium: &AtmosphereMedium, r: f32, direction: Vec3) -> Vec2 {
    let u = direction.z.atan2(direction.x) / TAU;
    let (horizon, ground, zenith) = zenith_angles(medium, r, direction);
    let v = if zenith < horizon {
        0.5 * (1.0 - (1.0 - zenith / horizon).sqrt())
    } else {
        0.5 * (1.0 + ((zenith - horizon) / ground).min(1.0).sqrt())
    };
    let rows = SKY_VIEW_SIZE.height as f32;
    Vec2::new(u, (v * (rows - 1.0) + 0.5) / rows)
}

/// A filtered read of the sky-view table at `uv`, repeating along u and
/// clamped along v, as the sky's sampler reads it.
fn sample_sky_view(table: &[Vec3], uv: Vec2) -> Vec3 {
    let [width, height] = [SKY_VIEW_SIZE.width as i32, SKY_VIEW_SIZE.height as i32];
    let position = uv * Vec2::new(width as f32, height as f32) - 0.5;
    let low = position.floor();
    let weight = position - low;
    let texel = |dx: i32, dy: i32| {
        let x = (low.x as i32 + dx).rem_euclid(width);
        let y = (low.y as i32 + dy).clamp(0, height - 1);
        table[(y * width + x) as usize]
    };
    let top = texel(0, 0).lerp(texel(1, 0), weight.x);
    let bottom = texel(0, 1).lerp(texel(1, 1), weight.x);
    top.lerp(bottom, weight.y)
}

/// Which of the frame's pixels a check holds to which tolerance.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Region {
    Sky,
    Horizon,
    Disc,
}

/// What the sky shows at pixel `(x, y)` and the region it lies in, or
/// `None` on a disc's edge.
fn expected(
    medium: &AtmosphereMedium,
    view: &GpuSkyView,
    table: &[Vec3],
    rays: DMat4,
    x: u32,
    y: u32,
) -> Option<(Vec3, Region)> {
    let direction = pixel_direction(rays, x, y);
    let r = view.radius;
    let mut luminance = sample_sky_view(table, sky_view_uv(medium, r, direction));
    let (horizon, _, zenith) = zenith_angles(medium, r, direction);
    let mut region = if (zenith - horizon).abs() < HORIZON_BAND {
        Region::Horizon
    } else {
        Region::Sky
    };
    for light in &view.lights {
        let (cosine, solid_angle) = light.disc();
        if solid_angle <= 0.0 {
            continue;
        }
        let along = direction.dot(light.direction());
        if (along - cosine).abs() < DISC_EDGE {
            return None;
        }
        if along >= cosine {
            region = Region::Disc;
            luminance += light.illuminance() * medium.transmittance_to_top(r, direction.y).to_glam() / solid_angle;
        }
    }
    Some((luminance.min(Vec3::splat(HALF_MAX)), region))
}

/// Check the frame against the CPU model, returning the pixels that lie in
/// a disc.
fn check_frame(app: &App, frame: &[Vec3], table: &[Vec3], rays: DMat4, scene: &str) -> Vec<[u32; 2]> {
    let view = app
        .world
        .resource::<AtmosphereLuts>()
        .view()
        .expect("the view has sky inputs");
    let medium = Atmosphere::default().medium();
    let expected = |x, y| expected(&medium, &view, table, rays, x, y);
    let pixels: Vec<([u32; 2], Region)> = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| [x, y]))
        .filter_map(|[x, y]| expected(x, y).map(|(_, region)| ([x, y], region)))
        .collect();
    for (region, tolerance) in [
        (Region::Sky, SKY_TOLERANCE),
        (Region::Horizon, HORIZON_TOLERANCE),
        (Region::Disc, DISC_TOLERANCE),
    ] {
        let texels: Vec<[u32; 2]> = pixels
            .iter()
            .filter(|(_, of)| *of == region)
            .map(|&(texel, _)| texel)
            .collect();
        if texels.is_empty() {
            assert_eq!(region, Region::Horizon, "{scene}: no {region:?} pixel");
            continue;
        }
        let (error, at) = worst_error(frame, WIDTH, &texels, |x, y| {
            expected(x, y).expect("a pixel off the discs' edges").0
        });
        eprintln!("physical sky ({scene}, {region:?}): worst error {error} at {at}");
        assert!(
            error <= tolerance,
            "physical sky ({scene}, {region:?}) error {error} exceeds {tolerance} at {at}"
        );
    }
    pixels
        .into_iter()
        .filter(|&(_, region)| region == Region::Disc)
        .map(|(texel, _)| texel)
        .collect()
}

/// The view's lights have discs of these angular diameters, in radians, or
/// none.
fn assert_discs(app: &App, angular_diameters: [Option<f64>; 2]) {
    let view = app
        .world
        .resource::<AtmosphereLuts>()
        .view()
        .expect("the view has sky inputs");
    for (light, angular_diameter) in view.lights.iter().zip(angular_diameters) {
        let (cosine, solid_angle) = light.disc();
        let Some(angular_diameter) = angular_diameter else {
            assert_eq!(solid_angle, 0.0, "light {light:?} has a disc");
            continue;
        };
        let radius = 0.5 * angular_diameter;
        let expected_solid_angle = (std::f64::consts::TAU * (1.0 - radius.cos())) as f32;
        assert!(
            (cosine - radius.cos() as f32).abs() <= 2e-7
                && (solid_angle - expected_solid_angle).abs() <= 1e-5 * expected_solid_angle,
            "light {light:?} has no disc {angular_diameter} radians across"
        );
    }
}

fn sun_with_disc(
    atmosphere_light: AtmosphereLight,
    color: Vec3,
    intensity: f32,
    angular_diameter: f32,
) -> DirectionalLight3D {
    sun(atmosphere_light, color, intensity)
        .with_angular_diameter(angular_diameter)
        .unwrap()
}

/// The view draws its sky-view table behind the scene and the discs of the
/// atmosphere lights seen through the atmosphere, in its pre-exposed
/// luminance capped at what a half float holds; it draws none without an
/// atmosphere, and leaves the sky to a cubemap the scene authors.
pub(super) fn check_physical_sky(gpu: &GpuDevice) {
    let mut app = super::app(gpu);
    add_view(&mut app, gpu);
    let camera = app.world.spawn();
    let ground = Vec3::new(30.0, 100.0, -70.0);
    // The horizon, the sun and the table's longitude seam at +x in view.
    let rays = aim(&mut app, gpu, camera, ground, towards(12.0, 20.0));
    set_output(&mut app, Some(camera), 1.0e-4);
    assert!(render_sky(&mut app, gpu).is_none(), "no atmosphere");

    let atmosphere = app.world.spawn();
    app.world.insert(atmosphere, Atmosphere::default());
    let sun_color = Vec3::new(1.0, 0.96, 0.9);
    let primary = spawn_light(
        &mut app,
        sun_with_disc(AtmosphereLight::Primary, sun_color, 100_000.0, 3.0_f32.to_radians()),
        towards(20.0, 30.0),
    );
    let (frame, table) = render_sky(&mut app, gpu).expect("the view draws its physical sky");
    assert_discs(&app, [Some(f64::from(3.0_f32.to_radians())), None]);
    check_frame(&app, &frame, &table, rays, "near the ground, by day");

    // Exposed for the sky's own light, the sun's disc is past a half float.
    set_output(&mut app, Some(camera), 0.05);
    let (frame, table) = render_sky(&mut app, gpu).expect("the view draws its physical sky");
    let disc_pixels = check_frame(&app, &frame, &table, rays, "the sun's disc capped");
    assert!(
        disc_pixels
            .iter()
            .any(|&[x, y]| frame[(y * WIDTH + x) as usize] == Vec3::splat(HALF_MAX)),
        "no pixel of the sun's disc is capped"
    );

    let cubemap = app.world.spawn();
    app.world.insert(
        cubemap,
        SkyCubemap {
            positive_x: AssetId::new(),
            negative_x: AssetId::new(),
            positive_y: AssetId::new(),
            negative_y: AssetId::new(),
            positive_z: AssetId::new(),
            negative_z: AssetId::new(),
            ..SkyCubemap::default()
        },
    );
    assert!(render_sky(&mut app, gpu).is_none(), "a cubemap sky");
    app.world.remove::<SkyCubemap>(cubemap);

    // From 20 km at sunset, a moon beside the table's longitude seam at -x.
    let sun_towards = towards(-3.0, 30.0);
    let mut sun_wt = app
        .world
        .get_component_mut::<WorldTransform3D>(primary)
        .expect("the sun's transform");
    *sun_wt = acacia_ecs::engine::world_transform_3d(
        sun_wt.position().to_glam(),
        Quat::from_rotation_arc(Vec3::Z, -sun_towards),
        sun_wt.scale().to_glam(),
    );
    spawn_light(
        &mut app,
        sun_with_disc(
            AtmosphereLight::Secondary,
            Vec3::new(0.8, 0.85, 1.0),
            50.0,
            4.0_f32.to_radians(),
        ),
        towards(55.0, 185.0),
    );
    let high = Vec3::new(0.0, 20_000.0, 0.0);
    let rays = aim(&mut app, gpu, camera, high, towards(45.0, 190.0));
    set_output(&mut app, Some(camera), 0.02);
    let (frame, table) = render_sky(&mut app, gpu).expect("the view draws its physical sky");
    assert_discs(
        &app,
        [
            Some(f64::from(3.0_f32.to_radians())),
            Some(f64::from(4.0_f32.to_radians())),
        ],
    );
    check_frame(&app, &frame, &table, rays, "at 20 km, a moon at sunset");
}
