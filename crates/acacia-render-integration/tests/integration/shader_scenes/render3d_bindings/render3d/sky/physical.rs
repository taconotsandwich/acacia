//! The physical sky reaches the frame: over a scene with an atmosphere, a
//! view that draws a sky shows the atmosphere's blue above the horizon and
//! its sun's disc, behind the scene's geometry and in place of its clear.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Quaternion, Vector3};
use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_ecs::{World, WorldTransform3D};
use acacia_environment::{Atmosphere, EnvironmentPlugin};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::camera::ExposureMode;
use acacia_render::{CameraClearMode, FrameTarget, FrameTargetDescriptor, RenderTargetSettings};
use acacia_render3d::{Camera3D, ExposureSettings, MaterialId, MeshRenderer};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::{Mat4, Quat, Vec2, Vec3};

use acacia_shader_test_support::{loaded, shader_backend};

const WIDTH: u32 = 128;
const HEIGHT: u32 = 72;
/// A magenta neither the sky nor the scene shows.
const CLEAR: acacia_core::Color = acacia_core::Color::new(1.0, 0.0, 1.0, 1.0);
/// A sunlit scene's exposure.
const EV100: f32 = 14.0;
/// The sun's disc, radians across (3 degrees), wide enough to cover a few pixels.
const SUN_DIAMETER: f32 = 3.0_f32.to_radians();
const CAMERA: Vec3 = Vec3::new(0.0, 2.0, 0.0);
/// The camera looks along +Z, 10 degrees up: the horizon lies below the
/// middle of the frame.
const PITCH: f32 = -10.0;
/// A 4 m box on the ground to the camera's left, across the horizon.
const BOX: Vec3 = Vec3::new(6.0, 3.0, 20.0);
const BOX_SIZE: f32 = 4.0;
/// The sky is checked this far above the horizon, clear of the ground's
/// haze, and this far from the sun, clear of its aureole and its bloom.
const SKY_ELEVATION: f32 = 3.0;
const SUN_CLEARANCE: f32 = 20.0;
/// The least the sky's blue exceeds its red by, and the least blue it
/// shows, in display-referred 8-bit steps: half the least measured (9, in
/// the haze a few degrees above the horizon, and 152), the same at every
/// sample count and render scale, rounded down.
const BLUE_OVER_RED: i32 = 4;
const DIMMEST_BLUE: u8 = 76;

pub fn qualify(gpu: &GpuDevice) {
    let shaders = library(gpu);
    for sample_count in [1, 4] {
        for render_scale in [1.0, 0.75] {
            let case = format!("{sample_count}x at render scale {render_scale}");
            Scene::new(gpu, &shaders, sample_count, render_scale).draws_the_atmosphere_behind_the_scene(&case);
        }
    }
}

pub(super) fn library(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    let registry = crate::shader_scenes::shader_registry(vec![
        ("acacia-material", acacia_material::shader_registry::SHADER_VARIANT_SETS),
        ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
        ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
        ("acacia-post/post3d", acacia_post::shader_registry::POST3D_VARIANT_SETS),
        (
            "acacia-environment",
            acacia_environment::shader_registry::variant_sets(),
        ),
    ]);
    acacia_shader_test_support::shared_library(&registry, shader_backend(gpu))
}

/// Earth's atmosphere over a camera 2 m above the ground, a sun 25 degrees
/// up and 10 degrees to the camera's right, and an unlit red box.
struct Scene {
    gpu: GpuDevice,
    app: App,
    target: FrameTarget,
    view_proj: Mat4,
    sun: Vec3,
}

impl Scene {
    fn new(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, sample_count: u32, scale: f32) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(ShaderVariantCache::new(Arc::clone(shaders)));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        app.add_resource(RenderTargetSettings {
            sample_count,
            render_scale: scale,
            ..Default::default()
        });
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
        app.add_plugin(EnvironmentPlugin);
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
        let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
            .with_debug_readback()
            .create(gpu, &mut app.world.resource_mut::<TextureStore>());
        app.add_resource(target.clone());
        acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();

        let atmosphere = app.world.spawn();
        app.world.add_component(atmosphere, Atmosphere::default());
        let sun = towards(25.0, 100.0);
        let light = app.world.spawn();
        app.world.add_component(
            light,
            DirectionalLight3D::default()
                .with_atmosphere_light(AtmosphereLight::Primary)
                .with_intensity(100_000.0)
                .unwrap()
                .with_angular_diameter(SUN_DIAMETER)
                .unwrap(),
        );
        app.world.add_component(
            light,
            acacia_ecs::Transform3D::identity()
                .with_local_rotation(Quat::from_rotation_arc(Vec3::Z, -sun).to_script())
                .to_world(),
        );
        let view_proj = spawn_camera(&mut app.world);
        spawn_box(&mut app.world);
        Self {
            gpu: gpu.clone(),
            app,
            target,
            view_proj,
            sun,
        }
    }

    fn render(&mut self) -> Vec<[u8; 4]> {
        self.app.run_frame(FrameExecution::UpdateAndRender);
        let textures = self.app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &self.gpu,
            textures.texture(self.target.texture).unwrap(),
            self.target.width,
            self.target.height,
        ));
        pixels.as_chunks::<4>().0.to_vec()
    }

    /// The frame position of the point `point`, in pixels.
    fn project(&self, point: Vec3) -> Vec2 {
        let ndc = self.view_proj.project_point3(point);
        Vec2::new((ndc.x + 1.0) * 0.5 * WIDTH as f32, (1.0 - ndc.y) * 0.5 * HEIGHT as f32)
    }

    /// The direction the camera sees through the middle of pixel `(x, y)`.
    fn direction(&self, x: usize, y: usize) -> Vec3 {
        let inverse = self.view_proj.inverse();
        let ndc = Vec2::new(
            (x as f32 + 0.5) / WIDTH as f32 * 2.0 - 1.0,
            1.0 - (y as f32 + 0.5) / HEIGHT as f32 * 2.0,
        );
        let near = inverse.project_point3(ndc.extend(0.0));
        let far = inverse.project_point3(ndc.extend(1.0));
        (far - near).normalize()
    }

    /// No pixel keeps the clear; above the horizon and away from the sun the
    /// sky is blue; the sun's disc is white and brighter than any of that
    /// sky; and the box in front of the sky stays red.
    fn draws_the_atmosphere_behind_the_scene(&mut self, case: &str) {
        let pixels = self.render();
        let (low, high) = self.box_bounds();
        let sun = self.project(CAMERA + self.sun * 100.0);
        let sun_pixel = pixels[sun.y as usize * WIDTH as usize + sun.x as usize];
        assert!(
            sun_pixel[..3].iter().all(|&channel| channel >= 200),
            "{case}: the sun's disc at {sun} is {sun_pixel:?}, not white"
        );
        let mut sky = Vec::new();
        for (y, row) in pixels.chunks(WIDTH as usize).enumerate() {
            for (x, &pixel) in row.iter().enumerate() {
                assert!(
                    !(pixel[0] >= 200 && pixel[1] <= 60 && pixel[2] >= 200),
                    "{case}: ({x}, {y}) shows the clear, {pixel:?}"
                );
                let position = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                if position.cmpge(low - 1.0).all() && position.cmple(high + 1.0).all() {
                    continue;
                }
                let direction = self.direction(x, y);
                let elevation = direction.y.asin().to_degrees();
                let from_sun = direction.dot(self.sun).clamp(-1.0, 1.0).acos().to_degrees();
                if elevation >= SKY_ELEVATION && from_sun >= SUN_CLEARANCE {
                    sky.push(([x, y], pixel));
                }
            }
        }
        assert!(sky.len() > 1000, "{case}: only {} pixels of sky", sky.len());
        let blue_over_red = |pixel: [u8; 4]| i32::from(pixel[2]) - i32::from(pixel[0]);
        let (at, least_blue) = sky
            .iter()
            .copied()
            .min_by_key(|&(_, pixel)| blue_over_red(pixel))
            .unwrap();
        let (dimmest, brightest) = sky.iter().fold((u8::MAX, 0), |(low, high), (_, pixel)| {
            (low.min(pixel[2]), high.max(brightness(*pixel)))
        });
        eprintln!(
            "physical sky ({case}): sun {sun_pixel:?}, least blue {least_blue:?} at {at:?}, \
             dimmest blue {dimmest}, brightest sky {brightest}"
        );
        assert!(
            blue_over_red(least_blue) >= BLUE_OVER_RED,
            "{case}: the sky at {at:?} is {least_blue:?}, not blue"
        );
        assert!(dimmest >= DIMMEST_BLUE, "{case}: the sky's blue falls to {dimmest}");
        assert!(
            brightest < brightness(sun_pixel),
            "{case}: the sky is as bright as the sun's disc, {sun_pixel:?}"
        );
        let middle = (low + high) * 0.5;
        for dy in -2..=2 {
            for dx in -2..=2 {
                let (x, y) = (middle.x as i32 + dx, middle.y as i32 + dy);
                let pixel = pixels[(y * WIDTH as i32 + x) as usize];
                assert!(
                    pixel[0] >= 128 && pixel[1] <= 32 && pixel[2] <= 32,
                    "{case}: the box at ({x}, {y}) is {pixel:?}: the sky covers it"
                );
            }
        }
    }

    /// The frame rectangle the box's corners span, in pixels.
    fn box_bounds(&self) -> (Vec2, Vec2) {
        let mut low = Vec2::splat(f32::MAX);
        let mut high = Vec2::splat(f32::MIN);
        for corner in 0..8 {
            let offset = Vec3::new(
                if corner & 1 == 0 { -0.5 } else { 0.5 },
                if corner & 2 == 0 { -0.5 } else { 0.5 },
                if corner & 4 == 0 { -0.5 } else { 0.5 },
            );
            let position = self.project(BOX + offset * BOX_SIZE);
            low = low.min(position);
            high = high.max(position);
        }
        (low, high)
    }
}

fn brightness(pixel: [u8; 4]) -> u16 {
    pixel[..3].iter().map(|&channel| u16::from(channel)).sum()
}

/// The direction `elevation` degrees above the horizon and `azimuth`
/// degrees from +X towards +Z.
fn towards(elevation: f32, azimuth: f32) -> Vec3 {
    let (elevation, azimuth) = (elevation.to_radians(), azimuth.to_radians());
    Vec3::new(
        elevation.cos() * azimuth.cos(),
        elevation.sin(),
        elevation.cos() * azimuth.sin(),
    )
}

/// The camera, drawing the sky at a sunlit exposure, returning its
/// view-projection.
fn spawn_camera(world: &mut World) -> Mat4 {
    let camera = Camera3D::default()
        .with_clear_mode(CameraClearMode::Sky)
        .with_clear_color(CLEAR)
        .with_exposure(
            ExposureSettings::default()
                .with_mode(Some(ExposureMode::Fixed))
                .with_ev100(EV100)
                .with_compensation(0.0),
        )
        .unwrap();
    let transform = acacia_ecs::Transform3D::identity()
        .with_local_position(CAMERA.to_script())
        .with_local_rotation(Quat::from_rotation_x(PITCH.to_radians()).to_script())
        .with_local_scale(Vector3::ONE)
        .to_world();
    let view_proj = (camera.view_matrix(&transform) * camera.projection_matrix()).to_glam();
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(entity, transform);
    view_proj
}

/// The red box, unlit.
fn spawn_box(world: &mut World) {
    let material = MaterialId(AssetId::new());
    world.resource_mut::<MaterialStore>().insert(
        material,
        UnlitMaterial::default().with_base_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
    );
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    world.add_component(entity, MeshRenderer::default().with_material(material.into()));
    world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(BOX.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(BOX_SIZE))
            .to_world(),
    );
}
