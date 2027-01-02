//! A Camera3D inside a zone draws with the zone's look, and one outside it,
//! or off its layers, with its renderer's.

use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_core::{Quaternion, SettingOverride, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;
use acacia_post::{AcaciaColorGradingFeature, ColorGradingOverride};
use acacia_render::{AcaciaRenderer, FrameTarget};
use acacia_render3d::Camera3D;
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::engine::insert_zone_override;
use acacia_zone::{Zone3D, ZoneProfile, ZoneShape3D};
use glam::Vec3;

use super::{Pixel, bare_mixed_app, loaded, pixel, render};

/// Spawn a 10 m box zone at the origin on zone layer 1 whose grading takes
/// all colour out of the image.
fn spawn_grey_zone(app: &mut App) {
    let binding = app
        .world
        .resource::<acacia_zone::ZoneOverrideRegistry>()
        .register::<ColorGradingOverride>()
        .unwrap();
    let mut grading = ColorGradingOverride::default();
    grading.saturation = SettingOverride::set(0.0);
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &binding, grading).unwrap();
    let zone = app.world.spawn();
    app.world.add_component(
        zone,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(10.0)))
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_profile_handle(loaded(profile)),
    );
    app.world.add_component(
        zone,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::ZERO)
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
}

/// The pixel in the middle of the game view.
fn middle(app: &mut App, target: &FrameTarget, gpu: &GpuDevice) -> [u8; 4] {
    pixel(&render(app, target, gpu), 32)
}

/// An opaque pixel whose colour channels are equal, give or take rounding.
fn is_grey(got: [u8; 4]) -> bool {
    got[3] == 255 && got[..3].iter().all(|channel| channel.abs_diff(got[0]) <= 2)
}

#[test]
fn a_camera3d_inside_a_zone_grades_its_view_with_the_zone_look() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The Camera3D at the origin clears red, which the grading greys.
    let (mut app, target, camera3d) = bare_mixed_app(&gpu, false);
    app.world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(AcaciaColorGradingFeature::new()));
    acacia_zone::engine::install_zones(&mut app.world);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    spawn_grey_zone(&mut app);

    let inside = middle(&mut app, &target, &gpu);
    assert!(
        is_grey(inside) && !Pixel::Reddish.matches(inside),
        "inside the zone: {inside:?}"
    );

    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_zone_layers(acacia_zone::ZoneLayerMask::new(2));
    let off_layers = middle(&mut app, &target, &gpu);
    assert!(
        Pixel::Reddish.matches(off_layers),
        "off the zone's layers: {off_layers:?}"
    );

    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_zone_layers(acacia_zone::ZoneLayerMask::new(1));
    let mut wt = app.world.get_component_mut::<WorldTransform3D>(camera3d).unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(
        Vec3::new(20.0, 0.0, 0.0),
        wt.rotation().to_glam(),
        wt.scale().to_glam(),
    );
    let outside = middle(&mut app, &target, &gpu);
    assert!(Pixel::Reddish.matches(outside), "outside the zone: {outside:?}");
}
