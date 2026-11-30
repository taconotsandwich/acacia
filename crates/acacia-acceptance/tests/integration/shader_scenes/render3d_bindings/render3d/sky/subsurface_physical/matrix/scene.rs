use std::sync::{Arc, Mutex};

use acacia_app::{App, FrameExecution};
use acacia_core::AssetId;
use acacia_ecs::{Entity, GlobalTransform3D, RenderLayers, World};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_image::{ImageFormat, Texture};
use acacia_light3d::DirectionalLight3D;
use acacia_material::{DiffusionProfile, MaterialStore, PbrMaterial, SubsurfaceFeature};
use acacia_render::camera::{CurrentRenderCameraOutput, ExposureMode};
use acacia_render::{
    CurrentRenderCamera, FrameTarget, FrameTargetDescriptor, RenderFeature, RenderGraph,
    RenderPipeline, RenderTargetSettings, RenderingPath, ScreenSize,
};
use acacia_render3d::{Camera3D, MaterialId, MeshFilter3D, MeshRenderer3D, Projection};
use glam::Vec3;

use crate::shader_scenes::mixed_camera_jobs::{Extra, world_space_app};
use acacia_shader_test_support::loaded;

pub(super) const SIZE: u32 = 32;

pub(super) fn texture(size: u32, data: Vec<u8>) -> acacia_loader::Handle<Texture> {
    loaded(Texture {
        width: size,
        height: size,
        format: ImageFormat::Rgba8,
        data,
        mips: Vec::new(),
    })
}

pub(super) fn material() -> PbrMaterial {
    PbrMaterial {
        base_color: [0.5, 0.5, 0.5, 1.0],
        metallic: 0.0,
        roughness: 1.0,
        subsurface_mask: 1.0,
        subsurface_thickness: 0.4,
        diffusion_profile: Some(loaded(DiffusionProfile {
            scatter_distance: 0.05,
            scatter_color: Vec3::new(1.0, 0.4, 0.15),
            ..Default::default()
        })),
        ..Default::default()
    }
}

pub(super) fn normal(size: u32) -> acacia_loader::Handle<Texture> {
    texture(
        size,
        (0..size * size)
            .flat_map(|i| {
                if i % size < size / 2 {
                    [128, 128, 255, 255]
                } else {
                    [218, 128, 218, 255]
                }
            })
            .collect(),
    )
}

#[derive(Clone, Debug)]
pub(super) struct Observation {
    pub camera: Option<Entity>,
    pub source: String,
    pub split: bool,
    pub capture: bool,
    pub jitter: bool,
}

#[derive(Clone, Default)]
pub(super) struct Trace(Arc<Mutex<Vec<Observation>>>);
impl Trace {
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
    pub fn take(&self) -> Vec<Observation> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}
impl RenderFeature for Trace {
    fn id(&self) -> &'static str {
        "test::subsurface_matrix_trace"
    }
    fn name(&self) -> &str {
        "Subsurface matrix output trace"
    }
    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let camera = world.resource::<CurrentRenderCamera>();
        let output = world.resource::<CurrentRenderCameraOutput>();
        self.0.lock().unwrap().push(Observation {
            camera: camera.entity,
            source: graph.scene_color().to_owned(),
            split: graph.has_resource("sss_irradiance"),
            capture: output.capture,
            jitter: output.jitters,
        });
    }
}

pub(super) struct Scene {
    pub app: App,
    pub camera: Entity,
    pub mesh: Entity,
    pub target: FrameTarget,
    pub source_size: u32,
    pub width: u32,
    pub height: u32,
    pub trace: Trace,
}
impl Scene {
    pub fn new(
        gpu: &GpuDevice,
        samples: u32,
        scale: f32,
        width: u32,
        height: u32,
        material: PbrMaterial,
    ) -> Self {
        let extra = Extra {
            registries: &[],
            setup: |_| {},
        };
        let (mut app, _, camera, sprite) = world_space_app(gpu, samples, material, extra);
        assert!(app.world.despawn(sprite));
        let meshes: Vec<_> = app
            .world
            .entities()
            .filter(|&e| app.world.get_component::<MeshRenderer3D>(e).is_some())
            .collect();
        assert_eq!(meshes.len(), 1);
        let mesh = meshes[0];
        *app.world
            .get_component_mut::<GlobalTransform3D>(mesh)
            .unwrap() = GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 4.0),
            scale: Vec3::splat(2.0),
            ..Default::default()
        };
        app.world.add_component(mesh, RenderLayers(1));
        *app.world
            .get_component_mut::<GlobalTransform3D>(camera)
            .unwrap() = GlobalTransform3D::default();
        let view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        view.projection = Projection::Orthographic {
            left: -1.0,
            right: 1.0,
            bottom: -1.0,
            top: 1.0,
            near: 0.1,
            far: 10.0,
        };
        view.exposure.mode = Some(ExposureMode::Fixed);
        view.exposure.ev100 = 11.0;
        view.clear_color = [0.0, 0.0, 0.0, 1.0];
        view.culling_mask = 1;
        app.world
            .resource_mut::<RenderTargetSettings>()
            .render_scale = scale;
        let target = FrameTargetDescriptor::game_view(width, height)
            .with_debug_readback()
            .create(gpu, app.world.resource_mut::<TextureStore>());
        app.add_resource(target.clone());
        app.add_resource(ScreenSize { width, height });
        let light = app.world.spawn();
        app.world.add_component(
            light,
            DirectionalLight3D {
                intensity: 10_000.0,
                casts_shadows: false,
                ..Default::default()
            },
        );
        app.world.add_component(light, GlobalTransform3D::default());
        let pipeline = app.world.resource_mut::<RenderPipeline>();
        pipeline.shape_for(Some(RenderingPath::Deferred));
        pipeline.set_feature_enabled("acacia::anti_aliasing", false);
        pipeline.set_feature_enabled("acacia::bloom", false);
        acacia_render::config::insert_feature_in_canonical_order(
            pipeline,
            Box::new(SubsurfaceFeature::new()),
        );
        let trace = Trace::default();
        let at = pipeline.feature_index("acacia::opaque_unlit").unwrap();
        pipeline.insert_feature(at, Box::new(trace.clone()));
        Self {
            app,
            camera,
            mesh,
            target,
            source_size: (SIZE as f32 * scale) as u32,
            width,
            height,
            trace,
        }
    }
    pub fn set_sss(&mut self, enabled: bool) {
        assert!(
            self.app
                .world
                .resource_mut::<RenderPipeline>()
                .set_feature_enabled("acacia::subsurface", enabled)
        );
    }
    pub fn render(&mut self, gpu: &GpuDevice) -> Vec<[u8; 4]> {
        self.trace.clear();
        self.app.run_frame(FrameExecution::UpdateAndRender);
        gpu.poll_wait().unwrap();
        self.target
            .render_result()
            .expect("matrix output must submit");
        self.pixels(gpu)
    }
    pub fn pixels(&self, gpu: &GpuDevice) -> Vec<[u8; 4]> {
        let textures = self.app.world.resource::<TextureStore>();
        let data = pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(self.target.texture).unwrap(),
            self.width,
            self.height,
        ));
        assert_eq!(data.len(), (self.width * self.height * 4) as usize);
        data.as_chunks::<4>().0.to_vec()
    }
    pub fn spawn(&mut self, material: PbrMaterial, layer: u32, z: f32) -> Entity {
        let id = MaterialId(AssetId::new());
        self.app
            .world
            .resource_mut::<MaterialStore>()
            .insert(id, material);
        let entity = self.app.world.spawn();
        self.app.world.add_component(
            entity,
            MeshFilter3D {
                mesh: loaded(acacia_mesh::primitives::cube_mesh()),
                lod_meshes: Vec::new(),
            },
        );
        self.app.world.add_component(
            entity,
            MeshRenderer3D {
                material: id,
                ..Default::default()
            },
        );
        self.app.world.add_component(
            entity,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, z),
                scale: Vec3::splat(2.0),
                ..Default::default()
            },
        );
        self.app.world.add_component(entity, RenderLayers(layer));
        entity
    }
}

pub(super) fn exact(actual: &[[u8; 4]], expected: &[[u8; 4]], label: &str) {
    assert_eq!(actual.len(), expected.len());
    assert!(!actual.is_empty());
    let first = actual
        .iter()
        .zip(expected)
        .enumerate()
        .find(|(_, (a, b))| a != b);
    assert!(first.is_none(), "{label}: first unequal pixel {first:?}");
}
