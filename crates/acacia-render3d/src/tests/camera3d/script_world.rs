use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, AssetRef, Vector2, Vector3};
use acacia_ecs::Transform3D;
use acacia_gpu::TexturePool;
use acacia_render::camera::{CameraRenderType, ExposureMode};
use acacia_render::{RenderConvergence, ViewHistoryStore, ViewKey, ViewShape, ViewTarget};
use acacia_script_host::test_harness::ScriptHarness;
use glam::{Quat, Vec3};

use super::*;
use crate::exposure::{AutomaticExposure, ExposureSettings};
use crate::{CameraLens, ProjectionType};

fn harness_with_camera_resources() -> ScriptHarness {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(CameraOverlayStack::default());
    harness.insert_resource(ViewHistoryStore::default());
    harness.insert_resource(AutomaticExposure::default());
    harness.insert_resource(acacia_render::settings::AcaciaRenderPipelineAsset::default());
    harness.insert_resource(acacia_gpu::RuntimeRenderTextureRegistry::new());
    harness.insert_resource(acacia_render::render_texture_asset::AssetTargets::default());
    harness.insert_resource(acacia_app::engine::TimeState::new().into_time());
    harness
}

#[test]
fn camera3d_aspect_orthographic_size_renderer_and_screen_math_round_trip() {
    let mut persp = Camera3D::default()
        .with_projection_type(ProjectionType::Perspective)
        .with_aspect(2.0)
        .unwrap()
        .with_lens(
            CameraLens::default()
                .with_field_of_view(1.0)
                .with_near_clip(0.1)
                .with_far_clip(1000.0),
        )
        .unwrap();
    assert_eq!(persp.aspect(), 2.0);
    assert_eq!(persp.orthographic_size(), 20.0);
    persp.set_aspect(16.0 / 9.0).unwrap();
    assert!((persp.aspect() - 16.0 / 9.0).abs() < 1e-6);
    persp.set_orthographic_size(12.0).unwrap();
    assert_eq!(persp.orthographic_size(), 12.0);

    let id = AssetId::from_stable_name("camera3d.script.renderer");
    assert_eq!(persp.renderer(), AssetRef::nil());
    persp.set_renderer(AssetRef::new(id));
    assert_eq!(persp.renderer(), AssetRef::new(id));
    persp.set_renderer(AssetRef::nil());
    assert_eq!(persp.renderer(), AssetRef::nil());

    let ortho = Camera3D::default()
        .with_projection_type(ProjectionType::Orthographic)
        .with_aspect(2.0)
        .unwrap()
        .with_orthographic_size(8.0)
        .unwrap();
    assert!((ortho.aspect() - 2.0).abs() < 1e-6);
    assert!((ortho.orthographic_size() - 8.0).abs() < 1e-6);

    let transform = Transform3D::identity()
        .with_local_position(Vector3::new(3.0, 1.0, -2.0))
        .with_local_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4).to_script())
        .to_world();
    let target = (transform.position().to_glam() + (transform.rotation().to_glam() * Vec3::Z) * 10.0) + Vec3::Y * 1.5;
    let screen = persp
        .world_to_screen_point(&transform, target.to_script(), 1600.0, 900.0)
        .expect("projection succeeds");
    assert!((screen.z - 10.0).abs() < 1e-3);
    let back = persp
        .screen_to_world_point(&transform, screen, 1600.0, 900.0)
        .expect("unprojection succeeds");
    assert!((back.to_glam() - target).length() < 1e-2);
    let ray = persp
        .screen_point_to_ray(&transform, Vector2::new(screen.x, screen.y), 1600.0, 900.0)
        .expect("picking ray succeeds");
    assert!((ray.direction().length() - 1.0).abs() < 1e-5);
    assert_eq!(
        persp.world_to_screen_point(&transform, target.to_script(), 0.0, 900.0),
        Err(Camera3DError::InvalidViewport)
    );
    assert_eq!(
        persp.screen_point_to_ray(&transform, Vector2::new(f32::NAN, 0.0), 1600.0, 900.0),
        Err(Camera3DError::NonFiniteInput)
    );
}

#[test]
fn camera3d_script_world_calls_manage_main_overlays_cut_exposure_and_convergence() {
    let mut harness = harness_with_camera_resources();
    let low_base = harness.spawn();
    harness.add_component(low_base, Camera3D::default().with_priority(1));
    harness.add_component(low_base, Transform3D::identity().to_world());

    let high_base = harness.spawn();
    harness.add_component(
        high_base,
        Camera3D::default()
            .with_priority(5)
            .with_exposure(ExposureSettings {
                mode: Some(ExposureMode::Automatic),
                ev100: 14.0,
                ..ExposureSettings::default()
            })
            .unwrap(),
    );
    harness.add_component(high_base, Transform3D::identity().to_world());

    let overlay_a = harness.spawn();
    harness.add_component(
        overlay_a,
        Camera3D::default().with_render_type(CameraRenderType::Overlay),
    );
    let overlay_b = harness.spawn();
    harness.add_component(
        overlay_b,
        Camera3D::default().with_render_type(CameraRenderType::Overlay),
    );
    let plain = harness.spawn();

    let mut automatic = AutomaticExposure::default();
    automatic.set(high_base, 11.25);
    harness.insert_resource(automatic);

    let key = ViewKey {
        camera: Some(high_base),
        kind: Some(acacia_render::CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(acacia_render::FrameTargetKind::Swapchain),
    };
    let shape = ViewShape {
        render_size: (64, 64),
        output_size: (64, 64),
        renderer: None,
    };
    let mut pool = TexturePool::new();
    let mut history = ViewHistoryStore::default();
    let _ = history.begin(key, shape, None, &mut pool);
    let current = history.begin(key, shape, None, &mut pool);
    assert_eq!(current.frame_index(), 1);
    current.state().get_or_default::<RenderConvergence>().request_frames(3);
    harness.insert_resource(history);

    harness.ctx(high_base, |ctx| {
        assert_eq!(Camera3D::main(ctx), Some(high_base));
        assert_eq!(Camera3D::current_exposure_ev100(ctx, high_base), Ok(11.25));
        assert_eq!(
            Camera3D::current_exposure_ev100(ctx, plain),
            Err(Camera3DError::MissingCamera)
        );
        assert_eq!(Camera3D::is_converged(ctx, high_base), Ok(false));
        assert_eq!(Camera3D::is_converged(ctx, low_base), Ok(true));

        assert_eq!(Camera3D::overlay_stack(ctx, high_base), Ok(Vec::new()));
        assert_eq!(
            Camera3D::overlay_stack(ctx, overlay_a),
            Err(Camera3DError::NotBaseCamera)
        );
        assert_eq!(
            Camera3D::add_overlay(ctx, high_base, low_base),
            Err(Camera3DError::NotOverlayCamera)
        );
        Camera3D::add_overlay(ctx, high_base, overlay_a).expect("add overlay A");
        Camera3D::add_overlay(ctx, high_base, overlay_b).expect("add overlay B");
        assert_eq!(Camera3D::overlay_stack(ctx, high_base), Ok(vec![overlay_a, overlay_b]));

        Camera3D::remove_overlay(ctx, high_base, overlay_a).expect("remove overlay A");
        assert_eq!(Camera3D::overlay_stack(ctx, high_base), Ok(vec![overlay_b]));

        // Atomic validation refuses invalid slice without mutating existing stack.
        assert_eq!(
            Camera3D::set_overlay_stack(ctx, high_base, &[overlay_a, low_base]),
            Err(Camera3DError::NotOverlayCamera)
        );
        assert_eq!(Camera3D::overlay_stack(ctx, high_base), Ok(vec![overlay_b]));

        Camera3D::set_overlay_stack(ctx, high_base, &[overlay_a]).expect("replace stack");
        assert_eq!(Camera3D::overlay_stack(ctx, high_base), Ok(vec![overlay_a]));

        Camera3D::clear_overlay_stack(ctx, high_base).expect("clear stack");
        assert_eq!(Camera3D::overlay_stack(ctx, high_base), Ok(Vec::new()));

        Camera3D::cut(ctx, high_base).expect("cut camera");
        assert_eq!(Camera3D::cut(ctx, plain), Err(Camera3DError::MissingCamera));

        let restarted = ctx
            .resource_mut::<ViewHistoryStore>()
            .expect("ViewHistoryStore resource")
            .begin(key, shape, None, &mut pool);
        assert_eq!(
            restarted.frame_index(),
            0,
            "cut must restart the camera's view history on the next render"
        );
    });
}
