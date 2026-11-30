//! The scene the direct-light tests render: a PBR wall in the plane z = 0
//! filling the view of a camera 3 m in front of it, lit by what each test
//! spawns, drawn with or without the light clusters.

use std::f32::consts::PI;
use std::fmt;
use std::sync::Arc;

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::AssetId;
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuDevice, TextureStore};
use acacia_material::{CameraUniformBuffer, CameraUniforms, DrawLists, MaterialStore, PbrMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::camera::ExposureMode;
use acacia_render::{
    FrameTargetDescriptor, RenderPipeline, RenderTargetSettings, RenderingPath, ScreenSize,
};
use acacia_render3d::{
    Camera3D, ExposureSettings, MaterialId, MeshFilter3D, MeshRenderer3D, Projection,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use acacia_shader_aot::build_shader_library;
use glam::{Mat4, Quat, Vec3};

use super::probe::{ClusterProbe, Frame, PROBE_SHADERS, PixelProbe, Probe};
use acacia_shader_test_support::{loaded, shader_backend};

/// The game view's width and height; `hdr` is this times the render scale.
pub(in crate::lighting) const SIZE: u32 = 64;

/// One way to draw the scene.
#[derive(Clone, Copy, Debug)]
pub(in crate::lighting) struct Config {
    pub(in crate::lighting) path: RenderingPath,
    pub(in crate::lighting) samples: u32,
    pub(in crate::lighting) scale: f32,
    /// Whether every lit pass shades only the lights its cluster lists, as
    /// the pipeline draws by default, or every light at every pixel.
    pub(in crate::lighting) clustered: bool,
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} at {}x, render scale {}{}",
            self.path,
            self.samples,
            self.scale,
            if self.clustered { "" } else { ", unclustered" }
        )
    }
}

/// Forward and deferred, at 1 and 4 samples, at render scale 1 and 0.5,
/// through the light clusters.
pub(in crate::lighting) fn configs() -> impl Iterator<Item = Config> {
    [RenderingPath::Forward, RenderingPath::Deferred]
        .into_iter()
        .flat_map(|path| {
            [1, 4].into_iter().flat_map(move |samples| {
                [1.0, 0.5].into_iter().map(move |scale| Config {
                    path,
                    samples,
                    scale,
                    clustered: true,
                })
            })
        })
}

/// The renderer's shaders and the probes'.
pub(in crate::lighting) fn shader_library(gpu: &GpuDevice) -> Arc<ShaderLibrary> {
    let registries = [
        (
            "acacia-material",
            acacia_material::shader_registry::SHADER_VARIANT_SETS,
        ),
        (
            "acacia-render3d",
            acacia_render3d::shader_registry::VARIANT_SETS,
        ),
        (
            "acacia-render",
            acacia_render::shader_registry::VARIANT_SETS,
        ),
        (
            "acacia-post",
            acacia_post::shader_registry::SHARED_VARIANT_SETS,
        ),
        (
            "acacia-post/post3d",
            acacia_post::shader_registry::POST3D_VARIANT_SETS,
        ),
        ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
        (
            "acacia-light3d",
            acacia_light3d::shader_registry::VARIANT_SETS,
        ),
        (
            "acacia-environment",
            acacia_environment3d_shader_aot::VARIANT_SETS,
        ),
        ("lighting-direct-test", PROBE_SHADERS),
    ];
    Arc::new(build_shader_library(&registries, &[shader_backend(gpu)]).unwrap())
}

/// The camera, 3 m in front of the wall looking down -Z, its view spanning
/// the wall from -1.5 m to 1.5 m both ways, at a fixed EV100 of 0.
fn camera() -> (Camera3D, GlobalTransform3D) {
    let camera = Camera3D {
        projection: Projection::Perspective {
            fov_y: 2.0 * 0.5f32.atan(),
            aspect: 1.0,
            near: 0.1,
            far: 50.0,
        },
        exposure: ExposureSettings {
            mode: Some(ExposureMode::Fixed),
            ev100: 0.0,
            compensation: 0.0,
            ..ExposureSettings::default()
        },
        ..Default::default()
    };
    let transform = GlobalTransform3D {
        position: Vec3::new(0.0, 0.0, 3.0),
        rotation: Quat::from_rotation_y(PI),
        scale: Vec3::ONE,
    };
    (camera, transform)
}

/// The camera's ray through the point (`x`, `y`) of a `width` x `height`
/// `hdr`, in pixels from its top left: where it leaves the camera's plane,
/// and how far it runs per metre of depth in front of the camera.
pub(in crate::lighting) fn view_ray(x: f32, y: f32, width: u32, height: u32) -> (Vec3, Vec3) {
    let (camera, transform) = camera();
    let inverse: Mat4 = (camera.projection_matrix() * camera.view_matrix(&transform)).inverse();
    let ndc_x = x / width as f32 * 2.0 - 1.0;
    let ndc_y = 1.0 - y / height as f32 * 2.0;
    let near = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 0.3));
    let far = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 0.6));
    // The camera looks down -Z, so depth d in front of it is z = eye.z - d.
    let step = (near - far) / (far.z - near.z);
    (near + step * (near.z - transform.position.z), step)
}

/// Where the camera sees the wall through the centre of pixel (`x`, `y`) of
/// a `width` x `height` `hdr`, counted from the top left.
pub(in crate::lighting) fn wall_point(x: u32, y: u32, width: u32, height: u32) -> Vec3 {
    let (origin, step) = view_ray(x as f32 + 0.5, y as f32 + 0.5, width, height);
    origin + step * eye().z
}

/// Where the camera looks from.
pub(in crate::lighting) fn eye() -> Vec3 {
    camera().1.position
}

/// A wall in front of a camera, drawn with one [`Config`].
pub(in crate::lighting) struct LitScene {
    gpu: GpuDevice,
    app: App,
    probe: Probe,
    clustered: bool,
    wall: Entity,
    camera: Entity,
}

impl LitScene {
    pub(in crate::lighting) fn new(
        gpu: &GpuDevice,
        shaders: &Arc<ShaderLibrary>,
        config: Config,
    ) -> Self {
        Self::with_hdr_format(
            gpu,
            shaders,
            config,
            RenderTargetSettings::default().hdr_format,
        )
    }

    pub(in crate::lighting) fn with_hdr_format(
        gpu: &GpuDevice,
        shaders: &Arc<ShaderLibrary>,
        config: Config,
        hdr_format: acacia_gpu::TextureFormat,
    ) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(ShaderVariantCache::new(shaders.clone()));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        // After the render core inserts the default settings, before the
        // plugins that build their pipelines at the sample count they name.
        app.add_resource(RenderTargetSettings {
            hdr_format,
            sample_count: config.samples,
            render_scale: config.scale,
            ..Default::default()
        });
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
        app.add_plugin(acacia_line::LinePlugin);
        app.add_resource(ScreenSize {
            width: SIZE,
            height: SIZE,
        });
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        app.world.register_component::<MeshFilter3D>("MeshFilter3D");
        app.world
            .register_component::<MeshRenderer3D>("MeshRenderer3D");
        let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
            .create(gpu, app.world.resource_mut::<TextureStore>());
        app.add_resource(target);
        let probe = Probe::new(gpu, shaders);
        app.add_resource(probe.clone());
        let pipeline = app.world.resource_mut::<RenderPipeline>();
        pipeline.shape_for(Some(config.path));
        let tonemap = pipeline.feature_index("acacia::tonemap").unwrap();
        pipeline.insert_feature(tonemap, Box::new(PixelProbe));
        if config.clustered {
            pipeline.insert_feature(tonemap, Box::new(ClusterProbe));
        } else {
            assert!(pipeline.remove_feature("acacia::light_clusters"));
        }
        let gbuffer = pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == "acacia::gbuffer" && feature.enabled);
        assert_eq!(gbuffer, config.path == RenderingPath::Deferred, "{config}");
        let (camera, transform) = camera();
        let entity = app.world.spawn();
        app.world.add_component(entity, camera);
        app.world.add_component(entity, transform);
        let wall = app.world.spawn();
        app.world.add_component(
            wall,
            MeshFilter3D {
                mesh: loaded(cube_mesh()),
                lod_meshes: Vec::new(),
            },
        );
        app.world.add_component(wall, MeshRenderer3D::default());
        app.world.add_component(
            wall,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, -0.5),
                rotation: Quat::IDENTITY,
                scale: Vec3::new(40.0, 40.0, 1.0),
            },
        );
        Self {
            gpu: gpu.clone(),
            app,
            probe,
            clustered: config.clustered,
            camera: entity,
            wall,
        }
    }

    /// Install the existing SSR path while keeping the pixel observer last.
    pub(in crate::lighting) fn add_ssr(&mut self, config: acacia_post::SsrConfig) {
        self.app
            .add_plugin(acacia_material::AdvancedRenderingPlugin::with_config(
                acacia_material::AdvancedRenderingConfig {
                    ssr: Some(config),
                    ..Default::default()
                },
            ));
        let pipeline = self.app.world.resource_mut::<RenderPipeline>();
        let observer = acacia_render::RenderFeature::id(&PixelProbe);
        assert!(pipeline.remove_feature(observer));
        let tonemap = pipeline.feature_index("acacia::tonemap").unwrap();
        pipeline.insert_feature(tonemap, Box::new(PixelProbe));
        assert!(
            pipeline.feature_index("acacia::ssr").unwrap()
                < pipeline.feature_index(observer).unwrap()
        );
    }

    pub(in crate::lighting) fn wall_entity(&self) -> Entity {
        self.wall
    }

    pub(in crate::lighting) fn without_temporal_accumulation(&mut self) {
        self.app
            .world
            .resource_mut::<RenderPipeline>()
            .remove_feature("acacia::temporal_aa");
    }

    pub(in crate::lighting) fn install_environment(&mut self) {
        self.app.add_plugin(acacia_environment::EnvironmentPlugin);
    }

    pub(in crate::lighting) fn world_mut(&mut self) -> &mut acacia_ecs::World {
        &mut self.app.world
    }

    /// Draw the wall in `material` from the next frame on.
    pub(in crate::lighting) fn paint(&mut self, material: PbrMaterial) {
        let id = MaterialId(AssetId::new());
        self.app
            .world
            .resource_mut::<MaterialStore>()
            .insert(id, material);
        self.app
            .world
            .get_component_mut::<MeshRenderer3D>(self.wall)
            .unwrap()
            .material = id;
    }

    pub(in crate::lighting) fn spawn<L: Send + Sync + 'static>(
        &mut self,
        light: L,
        transform: GlobalTransform3D,
    ) -> Entity {
        let entity = self.app.world.spawn();
        self.app.world.add_component(entity, light);
        self.app.world.add_component(entity, transform);
        entity
    }

    pub(in crate::lighting) fn despawn(&mut self, entity: Entity) {
        assert!(self.app.world.despawn(entity));
    }

    pub(super) fn expose(&mut self, ev100: f32) {
        self.app
            .world
            .get_component_mut::<Camera3D>(self.camera)
            .unwrap()
            .exposure
            .ev100 = ev100;
    }

    pub(in crate::lighting) fn orient_receiver(&mut self, rotation: Quat, culling_mask: u32) {
        let (_, source) = camera();
        *self
            .app
            .world
            .get_component_mut::<GlobalTransform3D>(self.camera)
            .unwrap() = GlobalTransform3D {
            position: rotation * source.position,
            rotation: rotation * source.rotation,
            scale: source.scale,
        };
        self.app
            .world
            .get_component_mut::<Camera3D>(self.camera)
            .unwrap()
            .culling_mask = culling_mask;
        let wall = self
            .app
            .world
            .get_component_mut::<GlobalTransform3D>(self.wall)
            .unwrap();
        wall.position = rotation * Vec3::new(0.0, 0.0, -0.5);
        wall.rotation = rotation;
    }

    /// Tilt only the receiver; the authored camera and its readback stay fixed.
    pub(in crate::lighting) fn tilt_receiver(&mut self, rotation: Quat) {
        let wall = self
            .app
            .world
            .get_component_mut::<GlobalTransform3D>(self.wall)
            .unwrap();
        wall.position = rotation * Vec3::new(0.0, 0.0, -0.5);
        wall.rotation = rotation;
    }

    pub(in crate::lighting) fn set_exposure(&mut self, ev100: f32) {
        self.app
            .world
            .get_component_mut::<Camera3D>(self.camera)
            .unwrap()
            .exposure
            .ev100 = ev100;
    }

    pub(in crate::lighting) fn duplicate_camera(&mut self) -> Entity {
        let camera = self
            .app
            .world
            .get_component::<Camera3D>(self.camera)
            .unwrap()
            .clone();
        let transform = *self
            .app
            .world
            .get_component::<GlobalTransform3D>(self.camera)
            .unwrap();
        let entity = self.app.world.spawn();
        self.app.world.add_component(entity, camera);
        self.app.world.add_component(entity, transform);
        entity
    }

    pub(in crate::lighting) fn render_retained_default(&mut self) -> (Frame, Mat4) {
        {
            let draws = self.app.world.resource::<DrawLists>();
            assert!(
                !draws.lit.is_empty() || !draws.gbuffer.is_empty() || !draws.forward_pbr.is_empty(),
                "retained default output requires actual prepared PBR geometry"
            );
        }
        let authored = self
            .app
            .world
            .get_component::<Camera3D>(self.camera)
            .unwrap()
            .clone();
        let transform = *self
            .app
            .world
            .get_component::<GlobalTransform3D>(self.camera)
            .unwrap();
        let view = authored.view_matrix(&transform);
        let proj = authored.projection_matrix();
        let view_proj = proj * view;
        let inverse = view_proj.inverse();
        let (near, far) = match &authored.projection {
            Projection::Perspective { near, far, .. } => (*near, *far),
            _ => panic!("the existing direct-light scene uses a perspective camera"),
        };
        let uploaded = CameraUniforms {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inverse.to_cols_array_2d(),
            camera_position: transform.position.to_array(),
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
        assert!(self.app.world.remove_component::<Camera3D>(self.camera));
        let mut camera_buffer = self
            .app
            .world
            .remove_resource::<CameraUniformBuffer>()
            .unwrap();
        let mut uploads = self
            .app
            .world
            .remove_resource::<FrameUploadBatch>()
            .unwrap();
        camera_buffer.queue_upload(
            &mut uploads,
            &self.app.world.resource::<BufferStore>(),
            &uploaded,
        );
        self.app.world.insert_resource(camera_buffer);
        self.app.world.insert_resource(uploads);
        acacia_material::render3d_pipeline_system(&mut self.app.world);
        self.gpu.poll_wait().unwrap();
        let frame = self.probe.frame(&self.gpu, self.clustered);
        self.app.world.insert(self.camera, authored);
        (frame, inverse)
    }

    pub(in crate::lighting) fn render(&mut self) -> Frame {
        self.app.run_frame(FrameExecution::UpdateAndRender);
        self.gpu.poll_wait().unwrap();
        self.probe.frame(&self.gpu, self.clustered)
    }
}
