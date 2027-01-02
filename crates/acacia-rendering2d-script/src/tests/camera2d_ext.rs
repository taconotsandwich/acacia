use acacia_core::Vector2;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::Transform2D;
use acacia_render::{CameraViewport, ScreenSize};
use acacia_render2d::{Camera2D, Camera2DError, PixelsPerUnit};
use acacia_script_host::test_harness::ScriptHarness;
use glam::Vec2;

use crate::Camera2DScriptExt;

fn approx(a: Vec2, b: Vec2) -> bool {
    (a - b).length() < 1e-4
}

#[test]
fn fit_viewport_updates_camera_zoom_and_refuses_invalid_inputs() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(ScreenSize::new(1280, 960));
    harness.insert_resource(PixelsPerUnit::new(100.0));

    let cam = harness.spawn();
    harness.add_component(
        cam,
        Camera2D::default()
            .with_viewport(CameraViewport {
                x: 0.25,
                y: 0.25,
                width: 0.5,
                height: 0.5,
            })
            .expect("valid viewport")
            .with_zoom(17.0)
            .expect("valid zoom"),
    );
    let plain = harness.spawn();
    let dead = harness.spawn();
    harness.destroy(dead);

    harness.ctx(cam, |ctx| {
        Camera2D::fit_viewport(ctx, cam, Vector2::new(5.12, 3.84)).expect("fit succeeds");
        let zoom = ctx.get_on::<Camera2D>(cam).unwrap().zoom();
        assert!((zoom - 1.25).abs() < 1e-5, "zoom = {zoom}, want 1.25");

        assert_eq!(
            Camera2D::fit_viewport(ctx, cam, Vector2::new(0.0, 4.0)),
            Err(Camera2DError::InvalidViewportFit)
        );
        assert_eq!(
            Camera2D::fit_viewport(ctx, cam, Vector2::new(f32::NAN, 4.0)),
            Err(Camera2DError::NonFiniteInput)
        );
        assert_eq!(
            Camera2D::fit_viewport(ctx, plain, Vector2::new(4.0, 4.0)),
            Err(Camera2DError::MissingCamera)
        );
        assert_eq!(
            Camera2D::fit_viewport(ctx, dead, Vector2::new(4.0, 4.0)),
            Err(Camera2DError::EntityDead)
        );
    });
}

#[test]
fn world_and_screen_point_conversions_round_trip_and_validate() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(ScreenSize::new(800, 600));
    harness.insert_resource(PixelsPerUnit::new(100.0));

    let world_cam = harness.spawn();
    harness.add_component(world_cam, Camera2D::default().with_zoom(2.0).expect("valid zoom"));
    harness.add_component(
        world_cam,
        Transform2D::identity()
            .with_local_position(Vector2::new(3.0, -1.5))
            .to_world(),
    );

    let local_cam = harness.spawn();
    harness.add_component(local_cam, Camera2D::default());
    harness.add_component(
        local_cam,
        Transform2D::identity().with_local_position(Vector2::new(-2.0, 4.0)),
    );

    let plain = harness.spawn();
    let dead = harness.spawn();
    harness.destroy(dead);

    harness.ctx(world_cam, |ctx| {
        let world_pt = Vec2::new(4.5, -0.5);
        let screen_pt = Camera2D::world_to_screen_point(ctx, world_cam, world_pt.to_script()).expect("project");
        assert!(
            approx(screen_pt.to_glam(), Vec2::new(700.0, 100.0)),
            "screen = {screen_pt:?}"
        );
        let back = Camera2D::screen_to_world_point(ctx, world_cam, screen_pt).expect("unproject");
        assert!(approx(back.to_glam(), world_pt), "back = {back:?}, want {world_pt:?}");

        // Fallback to Transform2D when WorldTransform2D is absent.
        let center_px =
            Camera2D::world_to_screen_point(ctx, local_cam, Vector2::new(-2.0, 4.0)).expect("local project");
        assert!(
            approx(center_px.to_glam(), Vec2::new(400.0, 300.0)),
            "center = {center_px:?}"
        );

        assert_eq!(
            Camera2D::world_to_screen_point(ctx, world_cam, Vector2::new(f32::INFINITY, 0.0)),
            Err(Camera2DError::NonFiniteInput)
        );
        assert_eq!(
            Camera2D::screen_to_world_point(ctx, world_cam, Vector2::new(0.0, f32::NAN)),
            Err(Camera2DError::NonFiniteInput)
        );
        assert_eq!(
            Camera2D::world_to_screen_point(ctx, plain, Vector2::ZERO),
            Err(Camera2DError::MissingCamera)
        );
        assert_eq!(
            Camera2D::screen_to_world_point(ctx, dead, Vector2::ZERO),
            Err(Camera2DError::EntityDead)
        );
    });
}

#[test]
fn world_and_screen_point_inherit_project_default_snap_mode() {
    use acacia_render2d::engine::PixelPerfectDefaults;
    use acacia_render2d::{PixelSnapMode, PixelUpscaleFilter};

    let mut harness = ScriptHarness::new();
    harness.insert_resource(ScreenSize::new(320, 180));
    harness.insert_resource(PixelsPerUnit::new(100.0));
    harness.insert_resource(PixelPerfectDefaults {
        pixel_snap_mode: PixelSnapMode::Transform,
        upscale_filter: PixelUpscaleFilter::Nearest,
    });

    let inherited = harness.spawn();
    harness.add_component(inherited, Camera2D::default());
    harness.add_component(
        inherited,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.004, 0.0))
            .to_world(),
    );

    let explicit_none = harness.spawn();
    harness.add_component(
        explicit_none,
        Camera2D::default().with_pixel_snap_mode(Some(PixelSnapMode::None)),
    );
    harness.add_component(
        explicit_none,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.004, 0.0))
            .to_world(),
    );

    harness.ctx(inherited, |ctx| {
        let snapped = Camera2D::world_to_screen_point(ctx, inherited, Vector2::ZERO).unwrap();
        assert!(
            approx(snapped.to_glam(), Vec2::new(160.0, 90.0)),
            "snapped = {snapped:?}"
        );
        let unsnapped = Camera2D::world_to_screen_point(ctx, explicit_none, Vector2::ZERO).unwrap();
        assert!(
            approx(unsnapped.to_glam(), Vec2::new(159.6, 90.0)),
            "unsnapped = {unsnapped:?}"
        );
    });
}
