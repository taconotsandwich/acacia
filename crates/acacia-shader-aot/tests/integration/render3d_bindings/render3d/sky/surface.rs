use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_environment::{Atmosphere, EnvironmentPlugin};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_material::{
    AlphaMode, LitMaterial, MaterialPipelineKind, MaterialStore, PbrMaterial, StylizedMaterial,
    UnlitMaterial,
};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::camera::ExposureMode;
use acacia_render::{CameraClearMode, FrameTargetDescriptor, RenderTargetSettings};
use acacia_render3d::{Camera3D, ExposureSettings, MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::{Quat, Vec3};

use crate::render2d_frame::loaded;

const SIZE: u32 = 32;

pub(super) struct SurfaceScene {
    pub samples: u32,
    pub scale: f32,
    pub forward: bool,
    pub transmission: f32,
    pub kind: MaterialPipelineKind,
    pub altitude: f32,
    pub role: AtmosphereLight,
    pub base_color: [f32; 4],
}

impl SurfaceScene {
    pub fn render(
        &self,
        gpu: &GpuDevice,
        shaders: &Arc<ShaderLibrary>,
        reference: bool,
    ) -> [u8; 3] {
        self.render_with(gpu, shaders, reference, |_| {})
    }

    pub fn render_with(
        &self,
        gpu: &GpuDevice,
        shaders: &Arc<ShaderLibrary>,
        reference: bool,
        configure: impl FnOnce(&mut App),
    ) -> [u8; 3] {
        let pixels = self.render_pixels(gpu, shaders, reference, configure);
        let center = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
        pixels[center..center + 3].try_into().unwrap()
    }

    pub fn render_pixels(
        &self,
        gpu: &GpuDevice,
        shaders: &Arc<ShaderLibrary>,
        reference: bool,
        configure: impl FnOnce(&mut App),
    ) -> Vec<u8> {
        self.render_readback(gpu, shaders, reference, configure, |_, pixels, ()| pixels)
    }

    pub fn render_readback<C, R>(
        &self,
        gpu: &GpuDevice,
        shaders: &Arc<ShaderLibrary>,
        reference: bool,
        configure: impl FnOnce(&mut App) -> C,
        readback: impl FnOnce(&App, Vec<u8>, C) -> R,
    ) -> R {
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
        let alpha_mode = if self.forward {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        };
        let store = app.world.resource_mut::<MaterialStore>();
        match self.kind {
            MaterialPipelineKind::Pbr => store.insert(
                material,
                PbrMaterial {
                    base_color: self.base_color,
                    transmission: self.transmission,
                    lobe_flags: if self.transmission > 0.0 {
                        acacia_material::MATERIAL_FLAG_TRANSMISSION
                    } else {
                        0
                    },
                    metallic: 0.0,
                    roughness: 1.0,
                    alpha_mode,
                    ..Default::default()
                },
            ),
            MaterialPipelineKind::Unlit => store.insert(
                material,
                UnlitMaterial {
                    base_color: self.base_color,
                    alpha_mode,
                    ..Default::default()
                },
            ),
            MaterialPipelineKind::Lit => store.insert(
                material,
                LitMaterial {
                    base_color: self.base_color,
                    alpha_mode,
                    ..Default::default()
                },
            ),
            MaterialPipelineKind::Stylized => store.insert(
                material,
                StylizedMaterial {
                    base_color: self.base_color,
                    shade_color: self.base_color,
                    rim_strength: 0.0,
                    matcap_strength: 0.0,
                    outline_width: 0.0,
                    alpha_mode,
                    ..Default::default()
                },
            ),
        };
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
        let configured = configure(&mut app);
        app.run_frame(FrameExecution::UpdateAndRender);
        target
            .render_result()
            .expect("surface frame renders successfully");
        let textures = app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(target.texture).unwrap(),
            SIZE,
            SIZE,
        ));
        drop(textures);
        readback(&app, pixels, configured)
    }
}
