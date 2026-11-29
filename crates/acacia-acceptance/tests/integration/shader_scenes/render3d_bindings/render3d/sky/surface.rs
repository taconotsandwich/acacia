use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution, Time};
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
use acacia_render::{
    CameraClearMode, FrameTarget, FrameTargetDescriptor, RenderPipeline, RenderTargetSettings,
};
use acacia_render3d::{Camera3D, ExposureSettings, MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::{Quat, Vec3};

use acacia_shader_test_support::loaded;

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
        SurfaceRenderer::new(gpu, shaders, self.samples)
            .render_readback(self, reference, configure, readback)
    }
}

pub(super) struct SurfaceRenderer {
    app: App,
    gpu: GpuDevice,
    target: FrameTarget,
    baseline: RenderPipeline,
    material: MaterialId,
    mesh: acacia_loader::Handle<acacia_mesh::Mesh>,
}

impl SurfaceRenderer {
    /// A renderer whose material pipelines are built for `sample_count`. A
    /// scene with another count rebuilds them before its frame, and on
    /// llvmpipe each set takes seconds and about a gigabyte to build, so a
    /// renderer made for one scene starts at that scene's count.
    pub fn new(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, sample_count: u32) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(ShaderVariantCache::new(Arc::clone(shaders)));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        app.add_resource(RenderTargetSettings {
            sample_count,
            render_scale: 1.0,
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

        let baseline = app.world.resource::<RenderPipeline>().clone();
        Self {
            app,
            gpu: gpu.clone(),
            target,
            baseline,
            material: MaterialId(AssetId::new()),
            mesh: loaded(cube_mesh()),
        }
    }

    pub fn render(&mut self, scene: &SurfaceScene, reference: bool) -> [u8; 3] {
        self.render_with(scene, reference, |_| {})
    }

    pub fn render_with(
        &mut self,
        scene: &SurfaceScene,
        reference: bool,
        configure: impl FnOnce(&mut App),
    ) -> [u8; 3] {
        let pixels = self.render_pixels(scene, reference, configure);
        let center = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
        pixels[center..center + 3].try_into().unwrap()
    }

    pub fn render_pixels(
        &mut self,
        scene: &SurfaceScene,
        reference: bool,
        configure: impl FnOnce(&mut App),
    ) -> Vec<u8> {
        self.render_readback(scene, reference, configure, |_, pixels, ()| pixels)
    }

    pub fn render_readback<C, R>(
        &mut self,
        scene: &SurfaceScene,
        reference: bool,
        configure: impl FnOnce(&mut App) -> C,
        readback: impl FnOnce(&App, Vec<u8>, C) -> R,
    ) -> R {
        let app = &mut self.app;
        let gpu = &self.gpu;
        let target = &self.target;
        // Every reused case has fresh entity generations and camera history.
        let entities: Vec<_> = app.world.entities().collect();
        for entity in entities {
            assert!(app.world.despawn(entity));
        }
        app.add_resource(Time::new());
        app.add_resource(self.baseline.clone());
        app.add_resource(RenderTargetSettings {
            sample_count: scene.samples,
            render_scale: scene.scale,
            ..Default::default()
        });
        let atmosphere = Atmosphere::default();
        let sun = Vec3::new(0.0, 0.05, -1.0).normalize();
        let radius = atmosphere.planet_radius + atmosphere.altitude(scene.altitude).max(0.01);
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
                    scene.role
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
                position: Vec3::new(0.0, scene.altitude, 0.0),
                ..Default::default()
            },
        );
        let material = self.material;
        let alpha_mode = if scene.forward {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        };
        let store = app.world.resource_mut::<MaterialStore>();
        match scene.kind {
            MaterialPipelineKind::Pbr => store.insert(
                material,
                PbrMaterial {
                    base_color: scene.base_color,
                    transmission: scene.transmission,
                    lobe_flags: if scene.transmission > 0.0 {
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
                    base_color: scene.base_color,
                    alpha_mode,
                    ..Default::default()
                },
            ),
            MaterialPipelineKind::Lit => store.insert(
                material,
                LitMaterial {
                    base_color: scene.base_color,
                    alpha_mode,
                    ..Default::default()
                },
            ),
            MaterialPipelineKind::Stylized => store.insert(
                material,
                StylizedMaterial {
                    base_color: scene.base_color,
                    shade_color: scene.base_color,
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
                mesh: self.mesh.clone(),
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
                position: Vec3::new(0.0, scene.altitude, 4.0),
                scale: Vec3::splat(2.0),
                ..Default::default()
            },
        );
        let configured = configure(app);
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
        readback(app, pixels, configured)
    }
}
