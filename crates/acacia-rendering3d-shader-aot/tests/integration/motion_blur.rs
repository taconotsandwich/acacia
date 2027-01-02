use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_post::{AcaciaMotionBlurFeature, MotionBlurConfig};
use acacia_render::{AcaciaRenderer, CameraRenderOverrides, FrameTarget};
use acacia_render3d::{Camera3D, MeshFilter, MeshRenderer};
use acacia_zone::engine::ZoneProfileHandle;
use glam::Vec2;

use crate::motion_vectors::{covering, spawn_cube, unlit_blue};
use crate::scene_fixture::{Pixel, composed_mixed_app, look_orthographically, pixel, render};

struct BlurView {
    app: App,
    target: FrameTarget,
    camera: Entity,
    cube: Entity,
}

impl BlurView {
    fn new(gpu: &GpuDevice, samples: u32, amount: f32) -> Self {
        let (mut app, target, camera) = composed_mixed_app(gpu, false, &[], true, samples);
        look_orthographically(&mut app, camera);
        app.world.register_component::<MeshFilter>("MeshFilter");
        app.world.register_component::<MeshRenderer>("MeshRenderer");
        app.world
            .register_component::<CameraRenderOverrides>("CameraRenderOverrides");
        let mut overrides = CameraRenderOverrides::default();
        overrides.set_feature_enabled("acacia::motion_blur", true);
        app.world.add_component(camera, overrides);
        let cube = spawn_cube(&mut app, unlit_blue(), Vec2::new(8.0, 24.0));
        spawn_cube(&mut app, unlit_blue(), Vec2::new(44.0, 24.0));
        let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
        pipeline.set_feature_enabled("acacia::anti_aliasing", false);
        pipeline.set_feature_enabled("acacia::bloom", false);
        pipeline.add_feature(Box::new(AcaciaMotionBlurFeature::with_config(MotionBlurConfig {
            amount,
            max_blur_radius: 0.1,
            sample_count: 24,
        })));
        Self {
            app,
            target,
            camera,
            cube,
        }
    }

    fn frame(&mut self, gpu: &GpuDevice) -> Vec<u8> {
        render(&mut self.app, &self.target, gpu)
    }

    fn move_cube(&mut self, x: f32) {
        *self.app.world.get_component_mut::<WorldTransform3D>(self.cube).unwrap() = covering(Vec2::new(x, 24.0));
    }
}

#[test]
fn movement_blurs_only_while_the_camera_opts_in_and_the_object_moves() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        let mut view = BlurView::new(&gpu, samples, 1.0);
        let first = view.frame(&gpu);
        assert!(Pixel::Reddish.matches(pixel(&first, 7)));
        assert!(Pixel::Bluish.matches(pixel(&first, 8)));
        view.move_cube(16.0);
        let moving = view.frame(&gpu);
        let trail = pixel(&moving, 15);
        assert!(trail[0] >= 48 && trail[2] >= 24, "moving edge at {samples}x: {trail:?}");
        assert!(
            Pixel::Bluish.matches(pixel(&moving, 50)),
            "the static object stays sharp"
        );
        let stopped = view.frame(&gpu);
        assert!(Pixel::Reddish.matches(pixel(&stopped, 15)));
        assert!(Pixel::Bluish.matches(pixel(&stopped, 16)));
        view.app.world.remove_component::<CameraRenderOverrides>(view.camera);
        view.move_cube(24.0);
        let disabled = view.frame(&gpu);
        assert!(Pixel::Reddish.matches(pixel(&disabled, 23)));
        assert!(Pixel::Bluish.matches(pixel(&disabled, 24)));
    }
}

#[test]
fn zero_amount_keeps_a_moving_edge_sharp_whatever_the_shutter_time() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut view = BlurView::new(&gpu, 1, 0.0);
    view.frame(&gpu);
    view.app
        .world
        .get_component_mut::<Camera3D>(view.camera)
        .unwrap()
        .set_shutter_time(1.0)
        .unwrap();
    view.move_cube(16.0);
    let moving = view.frame(&gpu);
    assert!(Pixel::Reddish.matches(pixel(&moving, 15)));
    assert!(Pixel::Bluish.matches(pixel(&moving, 16)));
}

#[test]
fn camera_movement_blurs_static_objects() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut view = BlurView::new(&gpu, 1, 1.0);
    view.move_cube(16.0);
    view.frame(&gpu);
    let current = *view.app.world.get_component::<WorldTransform3D>(view.camera).unwrap();
    *view
        .app
        .world
        .get_component_mut::<WorldTransform3D>(view.camera)
        .unwrap() = acacia_ecs::engine::world_transform_3d(
        current.position().to_glam() + glam::Vec3::new(8.0, 0.0, 0.0),
        current.rotation().to_glam(),
        current.scale().to_glam(),
    );
    let moving = view.frame(&gpu);
    let edge = pixel(&moving, 24);
    assert!(edge[0] >= 48 && edge[2] >= 24, "camera-motion edge: {edge:?}");
    let stopped = view.frame(&gpu);
    assert!(Pixel::Reddish.matches(pixel(&stopped, 24)));
}

#[test]
fn physical_shutter_setting_does_not_control_blur_amount() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let trails = [0.00001, 1.0].map(|shutter_time| {
        let mut view = BlurView::new(&gpu, 1, 1.0);
        view.app
            .world
            .get_component_mut::<Camera3D>(view.camera)
            .unwrap()
            .set_shutter_time(shutter_time)
            .unwrap();
        view.frame(&gpu);
        view.move_cube(16.0);
        pixel(&view.frame(&gpu), 15)
    });
    assert_eq!(
        trails[0], trails[1],
        "fixed exposure leaves blur independent of shutter"
    );
    assert!(trails[0][2] >= 24);
}

#[test]
fn zones_enable_motion_blur_and_control_amount_and_radius() {
    use acacia_core::SettingOverride;
    use acacia_post::MotionBlurOverride;
    use acacia_shader_test_support::loaded;
    use acacia_zone::engine::insert_zone_override;
    use acacia_zone::{Zone3D, ZoneProfile};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        let mut view = BlurView::new(&gpu, samples, 1.0);
        view.app.world.remove_component::<CameraRenderOverrides>(view.camera);
        acacia_zone::engine::install_zones(&mut view.app.world);
        acacia_post::install_fullscreen_pipelines(&mut view.app.world);
        let binding = view
            .app
            .world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register::<MotionBlurOverride>()
            .unwrap();
        let zone = view.app.world.spawn();
        let profile = |amount, radius| {
            let mut motion_blur = MotionBlurOverride::default();
            motion_blur.enabled = SettingOverride::set(true);
            motion_blur.amount = SettingOverride::set(amount);
            motion_blur.max_blur_radius = SettingOverride::set(radius);
            let mut profile = ZoneProfile::default();
            insert_zone_override(&mut profile, &binding, motion_blur).unwrap();
            profile
        };
        view.app
            .world
            .add_component(zone, Zone3D::default().with_profile_handle(loaded(profile(1.0, 0.1))));
        view.app.world.add_component(zone, WorldTransform3D::default());
        view.frame(&gpu);
        view.move_cube(16.0);
        let edge = pixel(&view.frame(&gpu), 15);
        assert!(edge[0] >= 48 && edge[2] >= 24, "zone blur at {samples}x: {edge:?}");
        for (x, amount, radius) in [(24.0, 0.0, 0.1), (32.0, 1.0, 0.0)] {
            view.app
                .world
                .get_component_mut::<Zone3D>(zone)
                .unwrap()
                .set_profile_handle(loaded(profile(amount, radius)));
            view.move_cube(x);
            let sharp = view.frame(&gpu);
            assert!(Pixel::Reddish.matches(pixel(&sharp, x as u32 - 1)));
            assert!(Pixel::Bluish.matches(pixel(&sharp, x as u32)));
        }
    }
}
