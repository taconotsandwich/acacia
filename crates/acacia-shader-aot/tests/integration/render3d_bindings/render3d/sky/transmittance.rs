//! Atmosphere lights at a view match the same lights authored with the
//! CPU model's attenuated colour, through the complete frame renderer.

use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_environment::{Atmosphere, EnvironmentPlugin};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_material::{AlphaMode, MaterialStore, PbrMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::camera::ExposureMode;
use acacia_render::{CameraClearMode, FrameTargetDescriptor, RenderTargetSettings};
use acacia_render3d::{Camera3D, ExposureSettings, MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::{Quat, Vec3};

use crate::render2d_frame::loaded;

const SIZE: u32 = 32;

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            for forward in [false, true] {
                for (altitude, role) in [
                    (0.0, AtmosphereLight::Primary),
                    (20_000.0, AtmosphereLight::Secondary),
                ] {
                    let scene = Scene {
                        samples,
                        scale,
                        forward,
                        altitude,
                        role,
                    };
                    let actual = scene.render(gpu, &shaders, false);
                    let reference = scene.render(gpu, &shaders, true);
                    let error = actual
                        .iter()
                        .zip(reference)
                        .map(|(a, b)| a.abs_diff(b))
                        .max()
                        .unwrap();
                    eprintln!("atmosphere tint {samples}x scale={scale} forward={forward} altitude={altitude}: {actual:?} reference={reference:?} error={error}");
                    assert!(reference[0] > 20, "reference surface must receive light");
                    assert!(
                        error == 0,
                        "atmosphere light differs from attenuated reference by {error}"
                    );
                }
            }
        }
    }
}

struct Scene {
    samples: u32,
    scale: f32,
    forward: bool,
    altitude: f32,
    role: AtmosphereLight,
}

impl Scene {
    fn render(&self, gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, reference: bool) -> [u8; 3] {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(ShaderVariantCache::new(Arc::clone(shaders)));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        app.add_resource(RenderTargetSettings {
            sample_count: self.samples,
            render_scale: self.scale,
            ..Default::default()
        });
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
        app.add_plugin(EnvironmentPlugin);
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        app.world
            .register_component::<DirectionalLight3D>("DirectionalLight3D");
        let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
            .with_debug_readback()
            .create(gpu, app.world.resource_mut::<TextureStore>());
        app.add_resource(target.clone());

        let atmosphere = Atmosphere::default();
        let sun = Vec3::new(0.0, 0.05, -1.0).normalize();
        let radius = atmosphere.planet_radius + atmosphere.altitude(self.altitude).max(0.01);
        let transmission = atmosphere.medium().transmittance_to_top(radius, sun.y);
        let entity = app.world.spawn();
        app.world.add_component(entity, atmosphere);
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            DirectionalLight3D {
                atmosphere_light: if reference {
                    AtmosphereLight::None
                } else {
                    self.role
                },
                color: if reference { transmission } else { Vec3::ONE },
                intensity: 10_000.0,
                casts_shadows: false,
                ..Default::default()
            },
        );
        app.world.add_component(
            entity,
            GlobalTransform3D {
                rotation: Quat::from_rotation_arc(Vec3::Z, -sun),
                ..Default::default()
            },
        );
        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            Camera3D {
                clear_mode: CameraClearMode::SolidColor,
                exposure: ExposureSettings {
                    mode: Some(ExposureMode::Fixed),
                    ev100: 11.0,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        app.world.add_component(
            camera,
            GlobalTransform3D {
                position: Vec3::new(0.0, self.altitude, 0.0),
                ..Default::default()
            },
        );
        let material = MaterialId(AssetId::new());
        app.world.resource_mut::<MaterialStore>().insert(
            material,
            PbrMaterial {
                base_color: [0.5, 0.5, 0.5, 1.0],
                metallic: 0.0,
                roughness: 1.0,
                alpha_mode: if self.forward {
                    AlphaMode::Blend
                } else {
                    AlphaMode::Opaque
                },
                ..Default::default()
            },
        );
        let cube = app.world.spawn();
        app.world.add_component(
            cube,
            MeshFilter3D {
                mesh: loaded(cube_mesh()),
                lod_meshes: Vec::new(),
            },
        );
        app.world.add_component(
            cube,
            MeshRenderer3D {
                material,
                ..Default::default()
            },
        );
        app.world.add_component(
            cube,
            GlobalTransform3D {
                position: Vec3::new(0.0, self.altitude, 4.0),
                scale: Vec3::splat(2.0),
                ..Default::default()
            },
        );
        app.run_frame(FrameExecution::UpdateAndRender);
        let textures = app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(target.texture).unwrap(),
            SIZE,
            SIZE,
        ));
        let center = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
        pixels[center..center + 3].try_into().unwrap()
    }
}
