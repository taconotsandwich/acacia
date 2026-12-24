use acacia_ecs::WorldTransform3D;
use acacia_post::CameraEffectAvailability;
use acacia_render::CameraRenderOverrides;
use acacia_render3d::Camera3D;
use acacia_render3d::CameraLens;
use acacia_rendering_editor::viewport::test_support::capture::camera_effects::capture;
use acacia_rendering_editor::viewport::test_support::capture::camera_effects::game_camera;
use acacia_rendering_editor::viewport::test_support::capture::camera_effects::renderer;

#[test]
fn scene_view_copies_only_the_game_camera_lens_and_effects() {
    crate::initialize_editor_registry();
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
        .get_component::<WorldTransform3D>(renderer.camera)
        .unwrap();
    assert!(
        renderer
            .app
            .world
            .get_component::<CameraRenderOverrides>(renderer.camera)
            .is_none_or(|overrides| overrides.is_empty())
    );
    renderer.set_follow_game_camera_effects(true);
    capture(&mut renderer);
    let editor = renderer.app.world.get_component::<Camera3D>(renderer.camera).unwrap();
    let source = renderer.app.world.get_component::<Camera3D>(game).unwrap();
    let editor_overrides = renderer
        .app
        .world
        .get_component::<CameraRenderOverrides>(renderer.camera)
        .unwrap();
    // The optics follow the game camera; the field of view and clip planes
    // stay the editor view's own.
    assert_eq!(
        editor.lens(),
        CameraLens {
            field_of_view: before.lens().field_of_view,
            near_clip: before.lens().near_clip,
            far_clip: before.lens().far_clip,
            ..source.lens()
        }
    );
    assert_ne!(source.lens().field_of_view, before.lens().field_of_view);
    assert_eq!(editor_overrides.feature_enabled("acacia::depth_of_field"), Some(true));
    assert_eq!(editor_overrides.feature_enabled("acacia::motion_blur"), Some(true));
    assert_eq!(editor.projection_type(), before.projection_type());
    assert_eq!(editor.exposure(), before.exposure());
    assert_eq!(editor.shutter_time(), before.shutter_time());
    assert_eq!(editor.iso(), before.iso());
    let after_pose = renderer
        .app
        .world
        .get_component::<WorldTransform3D>(renderer.camera)
        .unwrap();
    assert_eq!(
        (after_pose.position(), after_pose.rotation(), after_pose.scale()),
        (pose.position(), pose.rotation(), pose.scale())
    );
    assert_eq!(source.lens().focus_distance, 2.5);
    assert_eq!(source.shutter_time(), 0.01);
    assert_eq!(source.iso(), 400.0);
}

#[test]
fn followed_effects_reset_when_the_game_camera_changes_or_disappears() {
    crate::initialize_editor_registry();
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
            .lens()
            .focus_distance,
        2.0
    );
    renderer.app.world.set_component_enabled::<Camera3D>(first, false);
    let second = game_camera(&mut renderer, 4.0);
    capture(&mut renderer);
    assert_eq!(
        renderer
            .app
            .world
            .get_component::<Camera3D>(renderer.camera)
            .unwrap()
            .lens()
            .focus_distance,
        4.0
    );
    renderer.app.world.despawn(second);
    capture(&mut renderer);
    let editor = renderer.app.world.get_component::<Camera3D>(renderer.camera).unwrap();
    // The optics reset; the editor view keeps its own framing.
    let lens = editor.lens();
    assert_eq!(
        lens,
        CameraLens {
            field_of_view: lens.field_of_view,
            near_clip: lens.near_clip,
            far_clip: lens.far_clip,
            ..CameraLens::default()
        }
    );
    drop(editor);
    assert!(
        renderer
            .app
            .world
            .get_component::<CameraRenderOverrides>(renderer.camera)
            .is_none_or(|overrides| overrides.is_empty())
    );
    assert!(!renderer.app.world.resource::<CameraEffectAvailability>().enabled);
    assert!(
        renderer.follows_game_camera_effects(),
        "missing camera resets optics, not the user's choice"
    );

    renderer.app.world.set_component_enabled::<Camera3D>(first, true);
    renderer.set_view_mode(acacia_editor_host::viewport_contract::ViewportViewMode::D2);
    capture(&mut renderer);
    assert!(!renderer.app.world.resource::<CameraEffectAvailability>().enabled);
    renderer.set_view_mode(acacia_editor_host::viewport_contract::ViewportViewMode::D3);
    capture(&mut renderer);
    assert_eq!(
        renderer
            .app
            .world
            .get_component::<Camera3D>(renderer.camera)
            .unwrap()
            .lens()
            .focus_distance,
        2.0
    );
    renderer.set_follow_game_camera_effects(false);
    capture(&mut renderer);
    assert!(
        renderer
            .app
            .world
            .get_component::<CameraRenderOverrides>(renderer.camera)
            .is_none_or(|overrides| overrides.is_empty())
    );
}

#[test]
fn an_unchanged_invalid_followed_lens_still_converges() {
    crate::initialize_editor_registry();
    let Some(mut renderer) = renderer() else {
        return;
    };
    let game = game_camera(&mut renderer, f32::NAN);
    {
        renderer.app.world.remove_component::<CameraRenderOverrides>(game);
        let mut camera = renderer.app.world.get_component_mut::<Camera3D>(game).unwrap();
        let mut lens = camera.lens();
        lens.aperture = f32::NAN;
        camera.set_lens(lens);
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
