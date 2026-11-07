use super::*;
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_post::CameraEffectAvailability;
use acacia_render3d::{Camera3D, CameraEffects, CameraLens};
use glam::{Quat, Vec3};

fn renderer() -> Option<ViewportRenderer> {
    crate::viewport_world::shared_test_gpu().map(|gpu| ViewportRenderer::new_with_gpu(16, 16, gpu))
}

fn game_camera(renderer: &mut ViewportRenderer, focus: f32) -> Entity {
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D {
            lens: CameraLens {
                sensor_height: 32.0,
                aperture: 1.4,
                focus_distance: focus,
                blade_count: 7,
                blade_rotation: 13.0,
            },
            effects: CameraEffects::ALL,
            shutter_time: 0.01,
            iso: 400.0,
            ..Default::default()
        },
    );
    renderer.app.world.add_component(
        camera,
        GlobalTransform3D {
            position: Vec3::new(20.0, 5.0, 1.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    camera
}

fn capture(renderer: &mut ViewportRenderer) {
    renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
}

#[test]
fn scene_view_copies_only_the_game_camera_lens_and_effects() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let game = game_camera(&mut renderer, 2.5);
    capture(&mut renderer);
    assert!(!renderer.follows_game_camera_effects());
    let before = renderer
        .app
        .world
        .get_component::<Camera3D>(renderer.camera)
        .unwrap()
        .clone();
    let pose = *renderer
        .app
        .world
        .get_component::<GlobalTransform3D>(renderer.camera)
        .unwrap();
    assert_eq!(before.effects, CameraEffects::NONE);
    renderer.set_follow_game_camera_effects(true);
    capture(&mut renderer);
    let editor = renderer
        .app
        .world
        .get_component::<Camera3D>(renderer.camera)
        .unwrap();
    let source = renderer.app.world.get_component::<Camera3D>(game).unwrap();
    assert_eq!(editor.lens, source.lens);
    assert_eq!(editor.effects, CameraEffects::ALL);
    assert_eq!(editor.projection, before.projection);
    assert_eq!(editor.exposure, before.exposure);
    assert_eq!(editor.shutter_time, before.shutter_time);
    assert_eq!(editor.iso, before.iso);
    let after_pose = renderer
        .app
        .world
        .get_component::<GlobalTransform3D>(renderer.camera)
        .unwrap();
    assert_eq!(
        (after_pose.position, after_pose.rotation, after_pose.scale),
        (pose.position, pose.rotation, pose.scale)
    );
    assert_eq!(source.lens.focus_distance, 2.5);
    assert_eq!(source.shutter_time, 0.01);
    assert_eq!(source.iso, 400.0);
}

#[test]
fn followed_effects_reset_when_the_game_camera_changes_or_disappears() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let first = game_camera(&mut renderer, 2.0);
    renderer.set_follow_game_camera_effects(true);
    capture(&mut renderer);
    assert_eq!(
        renderer
            .app
            .world
            .get_component::<Camera3D>(renderer.camera)
            .unwrap()
            .lens
            .focus_distance,
        2.0
    );
    renderer
        .app
        .world
        .set_component_enabled::<Camera3D>(first, false);
    let second = game_camera(&mut renderer, 4.0);
    capture(&mut renderer);
    assert_eq!(
        renderer
            .app
            .world
            .get_component::<Camera3D>(renderer.camera)
            .unwrap()
            .lens
            .focus_distance,
        4.0
    );
    renderer.app.world.despawn(second);
    capture(&mut renderer);
    let editor = renderer
        .app
        .world
        .get_component::<Camera3D>(renderer.camera)
        .unwrap();
    assert_eq!(editor.lens, CameraLens::default());
    assert_eq!(editor.effects, CameraEffects::NONE);
    drop(editor);
    assert!(
        !renderer
            .app
            .world
            .resource::<CameraEffectAvailability>()
            .enabled
    );
    assert!(
        renderer.follows_game_camera_effects(),
        "missing camera resets optics, not the user's choice"
    );

    renderer
        .app
        .world
        .set_component_enabled::<Camera3D>(first, true);
    renderer.set_view_mode(crate::viewport_contract::ViewportViewMode::D2);
    capture(&mut renderer);
    assert!(
        !renderer
            .app
            .world
            .resource::<CameraEffectAvailability>()
            .enabled
    );
    renderer.set_view_mode(crate::viewport_contract::ViewportViewMode::D3);
    capture(&mut renderer);
    assert_eq!(
        renderer
            .app
            .world
            .get_component::<Camera3D>(renderer.camera)
            .unwrap()
            .lens
            .focus_distance,
        2.0
    );
    renderer.set_follow_game_camera_effects(false);
    capture(&mut renderer);
    assert_eq!(
        renderer
            .app
            .world
            .get_component::<Camera3D>(renderer.camera)
            .unwrap()
            .effects,
        CameraEffects::NONE
    );
}

#[test]
fn an_unchanged_invalid_followed_lens_still_converges() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let game = game_camera(&mut renderer, f32::NAN);
    {
        let camera = renderer
            .app
            .world
            .get_component_mut::<Camera3D>(game)
            .unwrap();
        camera.effects = CameraEffects::NONE;
        camera.lens.aperture = f32::NAN;
    }
    renderer.set_follow_game_camera_effects(true);
    capture(&mut renderer);
    assert!(!renderer.needs_more_frames());
    capture(&mut renderer);
    assert!(
        !renderer.needs_more_frames(),
        "stable invalid values must not restart settling"
    );
}
