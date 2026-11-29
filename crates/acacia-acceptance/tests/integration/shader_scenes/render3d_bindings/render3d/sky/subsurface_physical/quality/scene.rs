use acacia_app::{App, FrameExecution};
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::PointLight3D;
use acacia_material::{DiffusionProfile, DiffusionProfileTable, PbrMaterial};
use acacia_render::camera::ExposureMode;
use acacia_render::{FrameTargetDescriptor, RenderPipeline, RenderTargetSettings, ScreenSize};
use acacia_render3d::{Camera3D, MeshRenderer3D, Projection};
use glam::Vec3;

use super::super::Frame;
use super::super::probe::{Capture, Probe};
use super::{DISTANCES, SIZE};
use crate::shader_scenes::mixed_camera_jobs::{Extra, world_space_app};
use acacia_shader_test_support::loaded;

pub(super) struct Scene {
    app: App,
    light: Entity,
    capture: Capture,
    intensity: f32,
    pub(super) scale: f32,
}

impl Scene {
    pub(super) fn new(
        gpu: &GpuDevice,
        probe: &std::sync::Arc<Probe>,
        samples: u32,
        channel: Option<usize>,
    ) -> Self {
        let scale = channel.map_or(DISTANCES[0], |c| DISTANCES[c]);
        let material = PbrMaterial {
            base_color: [1.0; 4],
            metallic: 0.0,
            roughness: 1.0,
            subsurface_mask: 1.0,
            diffusion_profile: Some(loaded(DiffusionProfile {
                scatter_color: Vec3::new(1.0, 0.4, 0.15),
                scatter_distance: DISTANCES[0],
                ..Default::default()
            })),
            ..Default::default()
        };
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
        *app.world
            .get_component_mut::<GlobalTransform3D>(meshes[0])
            .unwrap() = GlobalTransform3D {
            position: Vec3::new(0.0, 0.0, 61.0 * scale),
            scale: Vec3::new(124.0 * scale, 124.0 * scale, 2.0 * scale),
            ..Default::default()
        };
        *app.world
            .get_component_mut::<GlobalTransform3D>(camera)
            .unwrap() = GlobalTransform3D::default();
        let view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        view.projection = Projection::Orthographic {
            left: -60.0 * scale,
            right: 60.0 * scale,
            bottom: -60.0 * scale,
            top: 60.0 * scale,
            near: 0.1 * scale,
            far: 100.0 * scale,
        };
        view.exposure.mode = Some(ExposureMode::Fixed);
        view.exposure.ev100 = 0.0;
        view.clear_color = [0.0, 0.0, 0.0, 1.0];
        app.world
            .resource_mut::<RenderTargetSettings>()
            .render_scale = 1.0;
        let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
            .create(gpu, app.world.resource_mut::<TextureStore>());
        app.add_resource(target);
        app.add_resource(ScreenSize {
            width: SIZE,
            height: SIZE,
        });
        let light = app.world.spawn();
        app.world.add_component(
            light,
            PointLight3D {
                intensity: 0.0,
                range: 20.0 * scale,
                color: channel.map_or(Vec3::ONE, |c| {
                    Vec3::from_array(std::array::from_fn(|i| if i == c { 1.0 } else { 0.0 }))
                }),
                casts_shadows: false,
                ..Default::default()
            },
        );
        app.world.add_component(
            light,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, 50.0 * scale),
                ..Default::default()
            },
        );
        let pipeline = app.world.resource_mut::<RenderPipeline>();
        pipeline.shape_for(Some(acacia_render::RenderingPath::Deferred));
        acacia_render::config::insert_feature_in_canonical_order(
            pipeline,
            Box::new(acacia_material::SubsurfaceFeature::new()),
        );
        let capture = probe.install(&mut app, gpu, SIZE);
        Self {
            app,
            light,
            capture,
            intensity: 100_000.0 * scale * scale,
            scale,
        }
    }

    pub(super) fn render(&mut self, gpu: &GpuDevice, on: bool) -> Frame {
        self.app
            .world
            .get_component_mut::<PointLight3D>(self.light)
            .unwrap()
            .intensity = if on { self.intensity } else { 0.0 };
        self.app.run_frame(FrameExecution::UpdateAndRender);
        gpu.poll_wait().unwrap();
        let table = self.app.world.resource::<DiffusionProfileTable>();
        assert!(
            table
                .gpu_profiles()
                .iter()
                .any(|p| p.scatter[..3] == DISTANCES)
        );
        Frame::new(self.capture.read(&self.app, gpu), SIZE)
    }
}
