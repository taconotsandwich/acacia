use acacia_app::{App, FrameExecution};
use acacia_core::{Color, Vector3};
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::PointLight3D;
use acacia_material::{DiffusionProfileTable, PbrMaterial};
use acacia_render::camera::ExposureMode;
use acacia_render::{AcaciaRenderer, FrameTargetDescriptor, RenderTargetSettings, ScreenSize};
use acacia_render3d::{Camera3D, CameraLens, MeshRenderer, ProjectionType};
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
    pub(super) fn new(gpu: &GpuDevice, probe: &std::sync::Arc<Probe>, samples: u32, channel: Option<usize>) -> Self {
        let scale = channel.map_or(DISTANCES[0], |c| DISTANCES[c]);
        let material = PbrMaterial::default()
            .with_base_color(acacia_core::Color::WHITE)
            .with_metallic(0.0)
            .with_roughness(1.0)
            .with_subsurface(acacia_material::Subsurface {
                profile: Some(loaded(acacia_material::engine::diffusion_profile_from_data(
                    acacia_material::engine::DiffusionProfileData {
                        scatter_color: Vec3::new(1.0, 0.4, 0.15),
                        scatter_distance: DISTANCES[0],
                        ..Default::default()
                    },
                ))),
                mask: 1.0,
                ..Default::default()
            });
        let extra = Extra {
            registries: &[],
            setup: |_| {},
        };
        let (mut app, _, camera, sprite) = world_space_app(gpu, samples, material, extra);
        assert!(app.world.despawn(sprite));
        let meshes: Vec<_> = app
            .world
            .entities()
            .filter(|&e| app.world.get_component::<MeshRenderer>(e).is_some())
            .collect();
        assert_eq!(meshes.len(), 1);
        *app.world.get_component_mut::<WorldTransform3D>(meshes[0]).unwrap() = acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 0.0, 61.0 * scale))
            .with_local_scale(Vector3::new(124.0 * scale, 124.0 * scale, 2.0 * scale))
            .to_world();
        *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = WorldTransform3D::default();
        let mut view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        view.set_projection_type(ProjectionType::Orthographic {
            left: -60.0 * scale,
            right: 60.0 * scale,
            bottom: -60.0 * scale,
            top: 60.0 * scale,
        });
        let lens = view.lens();
        view.set_lens(CameraLens {
            near_clip: 0.1 * scale,
            far_clip: 100.0 * scale,
            ..lens
        });
        let mut exposure = view.exposure();
        exposure.mode = Some(ExposureMode::Fixed);
        exposure.ev100 = 0.0;
        view.set_exposure(exposure);
        view.set_clear_color([0.0, 0.0, 0.0, 1.0]);
        app.world.resource_mut::<RenderTargetSettings>().render_scale = 1.0;
        let target =
            FrameTargetDescriptor::game_view(SIZE, SIZE).create(gpu, &mut app.world.resource_mut::<TextureStore>());
        app.add_resource(target);
        app.add_resource(ScreenSize::new(SIZE, SIZE));
        let light = app.world.spawn();
        app.world.add_component(
            light,
            PointLight3D::default()
                .with_intensity(0.0)
                .unwrap()
                .with_range(20.0 * scale)
                .unwrap()
                .with_color(channel.map_or(Color::WHITE, |c| {
                    let [r, g, b] = std::array::from_fn(|i| if i == c { 1.0 } else { 0.0 });
                    Color::new(r, g, b, 1.0)
                }))
                .unwrap()
                .with_casts_shadows(false),
        );
        app.world.add_component(
            light,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(0.0, 0.0, 50.0 * scale))
                .to_world(),
        );
        let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
        pipeline.shape_for(Some(acacia_render::RenderingPath::Deferred));
        pipeline.add_feature(Box::new(acacia_material::AcaciaSubsurfaceFeature::new()));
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
            .set_intensity(if on { self.intensity } else { 0.0 })
            .unwrap();
        self.app.run_frame(FrameExecution::UpdateAndRender);
        gpu.poll_wait().unwrap();
        let table = self.app.world.resource::<DiffusionProfileTable>();
        assert!(table.gpu_profiles().iter().any(|p| p.scatter[..3] == DISTANCES));
        Frame::new(self.capture.read(&self.app, gpu), SIZE)
    }
}
