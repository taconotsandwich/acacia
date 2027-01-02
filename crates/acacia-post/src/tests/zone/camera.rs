use super::*;
use crate::{AcaciaDepthOfFieldFeature, AcaciaMotionBlurFeature};
use acacia_gpu::TexturePool;
use acacia_render::camera::{CurrentRenderCamera, CurrentRenderView};
use acacia_render::{
    CameraRenderOverrides, CameraSourceKind, FrameTargetKind, ViewHistoryStore, ViewKey, ViewShape, ViewTarget,
};
use acacia_render3d::Camera3D;

fn camera_world(dof: bool, motion_blur: bool) -> World {
    let mut world = zoned_world();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let camera = world.spawn();
    world.add_component(camera, Camera3D::default());
    if dof || motion_blur {
        let mut overrides = CameraRenderOverrides::default();
        if dof {
            overrides.set_feature_enabled("acacia::depth_of_field", true);
        }
        if motion_blur {
            overrides.set_feature_enabled("acacia::motion_blur", true);
        }
        world.add_component(camera, overrides);
    }
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    let projection = glam::camera::rh::proj::directx::perspective(1.0, 1.0, 0.1, 100.0);
    world.insert_resource(CurrentRenderView::new(
        Some(camera),
        acacia_render::camera::RenderViewSpace::World3D,
        projection,
        Quat::IDENTITY,
        None,
    ));
    let mut store = ViewHistoryStore::default();
    let mut pool = TexturePool::new();
    let key = ViewKey {
        camera: Some(camera),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    };
    let shape = ViewShape {
        render_size: (64, 64),
        output_size: (64, 64),
        renderer: None,
    };
    store.begin(key, shape, Some(projection), &mut pool);
    world.insert_resource(store.begin(key, shape, Some(projection), &mut pool));
    world.insert_resource(store);
    world
}

fn effect_passes(world: &World) -> (bool, bool) {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("opaque", |b| {
        b.write_color("hdr", HDR);
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });
    acacia_render::engine::run_feature_passes(&AcaciaDepthOfFieldFeature::new(), &mut graph, world);
    acacia_render::engine::run_feature_passes(&AcaciaMotionBlurFeature::new(), &mut graph, world);
    let names = acacia_render::debug::pass_names(&graph);
    (names.contains(&"dof_setup"), names.contains(&"motion_blur_color"))
}

fn profile(world: &World, enabled: bool) -> ZoneProfile {
    let mut profile = ZoneProfile::default();
    insert_zone_override(
        &mut profile,
        &world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        DepthOfFieldOverride {
            enabled: SettingOverride::set(enabled),
            ..Default::default()
        },
    )
    .unwrap();
    insert_zone_override(
        &mut profile,
        &world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register()
            .unwrap(),
        MotionBlurOverride {
            enabled: SettingOverride::set(enabled),
            ..Default::default()
        },
    )
    .unwrap();
    profile
}

#[test]
fn zones_enable_camera_effects_only_for_views_in_their_layers() {
    let mut world = camera_world(false, false);
    let p = profile(&world, true);
    spawn_zone(&mut world, p, 1.0);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);
    assert_eq!(effect_passes(&world), (true, true));
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 2);
    assert_eq!(effect_passes(&world), (false, false));
    view_at(&mut world, ZonePoint::Point3D(Vec3::splat(20.0)), 1);
    assert_eq!(effect_passes(&world), (false, false));
}

#[test]
fn zones_disable_camera_effects_at_half_weight_without_changing_the_camera() {
    let mut world = camera_world(true, true);
    let p = profile(&world, false);
    spawn_zone(&mut world, p, 0.5);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);
    assert_eq!(effect_passes(&world), (false, false));
    world.remove_resource::<CurrentRenderZones>();
    assert_eq!(effect_passes(&world), (true, true));
}

#[test]
fn camera_effect_settings_blend_and_never_exceed_the_renderers_radius_budget() {
    let mut world = camera_world(true, true);
    let p = {
        let registry = world.resource::<acacia_zone::ZoneOverrideRegistry>();
        let dof = registry.register::<DepthOfFieldOverride>().unwrap();
        let blur = registry.register::<MotionBlurOverride>().unwrap();
        let mut profile = ZoneProfile::default();
        insert_zone_override(
            &mut profile,
            &dof,
            DepthOfFieldOverride {
                max_blur_radius: SettingOverride::set(0.005),
                ..Default::default()
            },
        )
        .unwrap();
        insert_zone_override(
            &mut profile,
            &blur,
            MotionBlurOverride {
                amount: SettingOverride::set(0.1),
                max_blur_radius: SettingOverride::set(0.01),
                ..Default::default()
            },
        )
        .unwrap();
        profile
    };
    spawn_zone(&mut world, p, 0.5);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);
    let dof = crate::dof::current_lens_params(&world, 0.015).unwrap();
    assert!((dof.max_radius - 0.01).abs() < 1e-6);
    let blur = crate::motion_blur::current_params(
        &world,
        &RhiRenderGraph::new(64, 64),
        crate::MotionBlurConfig {
            sample_count: 32,
            ..Default::default()
        },
    )
    .unwrap();
    assert!((blur.amount - 0.3).abs() < 1e-6);
    assert!((blur.max_radius - 0.03).abs() < 1e-6);
    assert_eq!(blur.sample_count, 32);
    assert_eq!(
        crate::dof::current_lens_params(&world, 0.001).unwrap().max_radius,
        0.001
    );
    assert!(crate::dof::current_lens_params(&world, 0.0).is_none());
    assert!(
        crate::motion_blur::current_params(
            &world,
            &RhiRenderGraph::new(64, 64),
            crate::MotionBlurConfig {
                max_blur_radius: 0.0,
                ..Default::default()
            }
        )
        .is_none()
    );
}

#[test]
fn a_zone_that_sets_no_blur_radius_turns_motion_blur_off() {
    let config = crate::MotionBlurConfig::default();
    let blur = |radius: f32| {
        MotionBlurOverride {
            max_blur_radius: SettingOverride::set(radius),
            ..MotionBlurOverride::from_base(true, config)
        }
        .applied_to(config)
    };
    assert_eq!(blur(0.0), None);
    assert_eq!(blur(0.01).map(|applied| applied.max_blur_radius), Some(0.01));
}

#[test]
fn camera_effect_zones_keep_camera_defaults_below_half_weight() {
    let mut world = camera_world(true, true);
    let p = profile(&world, false);
    spawn_zone(&mut world, p, 0.49);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);
    assert_eq!(effect_passes(&world), (true, true));
}

#[test]
fn camera_motion_blur_requests_one_settling_frame_after_a_scene_edit() {
    use acacia_render::{CurrentViewHistory, RenderConvergence};
    let mut world = camera_world(false, true);
    let key = world.resource::<CurrentViewHistory>().key();
    let projection = world.resource::<CurrentRenderView>().unjittered_view_projection;
    let shape = ViewShape {
        render_size: (64, 64),
        output_size: (64, 64),
        renderer: None,
    };
    let mut store = world.remove_resource::<ViewHistoryStore>().unwrap();
    let mut pool = TexturePool::new();
    store.invalidate_convergence();
    for frame in 0..3 {
        let history = store.begin(key, shape, Some(projection), &mut pool);
        let convergence = history.state().get_or_default::<RenderConvergence>();
        world.insert_resource(history);
        effect_passes(&world);
        assert_eq!(
            convergence.remaining_frames(),
            u32::from(frame == 0),
            "only the changed frame asks for a static follow-up"
        );
        store.end_frame(&mut pool);
    }
    world
        .get_component_mut::<CameraRenderOverrides>(key.camera.unwrap())
        .unwrap()
        .clear_all();
    store.invalidate_convergence();
    let history = store.begin(key, shape, Some(projection), &mut pool);
    let convergence = history.state().get_or_default::<RenderConvergence>();
    world.insert_resource(history);
    effect_passes(&world);
    assert!(convergence.is_converged(), "disabled blur leaves no request");
}

#[test]
fn view_camera_effects_stay_suppressed_when_zones_enable_them() {
    let mut world = camera_world(false, false);
    let p = profile(&world, true);
    spawn_zone(&mut world, p, 1.0);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);
    let editor = world.resource::<CurrentRenderCamera>().entity.unwrap();
    world.insert_resource(crate::CameraEffectAvailability {
        camera: editor,
        enabled: false,
    });
    assert_eq!(
        effect_passes(&world),
        (false, false),
        "a view's explicit off gate must precede zone enablement"
    );

    let game = world.spawn();
    world.add_component(game, Camera3D::default());
    world.resource_mut::<CurrentRenderCamera>().entity = Some(game);
    assert_eq!(
        effect_passes(&world),
        (true, true),
        "another output in the same world retains normal zone evaluation"
    );
    world.resource_mut::<CurrentRenderCamera>().entity = Some(editor);
    world.resource_mut::<crate::CameraEffectAvailability>().enabled = true;
    assert_eq!(effect_passes(&world), (true, true));
    assert!(
        world
            .get_component::<CameraRenderOverrides>(editor)
            .is_none_or(|overrides| overrides.is_empty()),
        "view availability never rewrites authored overrides"
    );
}

#[test]
fn camera_render_overrides_settings_layer_between_renderer_and_zone_for_3d_lens_effects() {
    use acacia_core::SettingValue;

    let mut world = camera_world(true, true);
    let camera = world.resource::<CurrentRenderCamera>().entity.unwrap();
    {
        let mut overrides = world.get_component_mut::<CameraRenderOverrides>(camera).unwrap();
        overrides.set_feature_setting("acacia::depth_of_field", "max_blur_radius", SettingValue::Float(0.01));
        overrides.set_feature_setting("acacia::motion_blur", "amount", SettingValue::Float(0.8));
        overrides.set_feature_setting("acacia::motion_blur", "sample_count", SettingValue::UInt(24));
    }

    // Camera overrides win over renderer defaults before any zone applies.
    let dof_cam = crate::dof::current_lens_params(&world, 0.015).unwrap();
    assert!((dof_cam.max_radius - 0.01).abs() < 1e-6);
    let blur_cam =
        crate::motion_blur::current_params(&world, &RhiRenderGraph::new(64, 64), crate::MotionBlurConfig::default())
            .unwrap();
    assert!((blur_cam.amount - 0.8).abs() < 1e-6);
    assert_eq!(blur_cam.sample_count, 24);

    // Zone overrides blend on top of the camera-overridden base (Zone > Camera > Renderer).
    let profile = {
        let registry = world.resource::<ZoneOverrideRegistry>();
        let dof = registry.register::<DepthOfFieldOverride>().unwrap();
        let blur = registry.register::<MotionBlurOverride>().unwrap();
        let mut profile = ZoneProfile::default();
        insert_zone_override(
            &mut profile,
            &dof,
            DepthOfFieldOverride {
                max_blur_radius: SettingOverride::set(0.004),
                ..Default::default()
            },
        )
        .unwrap();
        insert_zone_override(
            &mut profile,
            &blur,
            MotionBlurOverride {
                amount: SettingOverride::set(0.2),
                ..Default::default()
            },
        )
        .unwrap();
        profile
    };
    spawn_zone(&mut world, profile, 0.5);
    view_at(&mut world, ZonePoint::Point3D(Vec3::ZERO), 1);

    let dof_zone = crate::dof::current_lens_params(&world, 0.015).unwrap();
    assert!((dof_zone.max_radius - 0.007).abs() < 1e-6);
    let blur_zone =
        crate::motion_blur::current_params(&world, &RhiRenderGraph::new(64, 64), crate::MotionBlurConfig::default())
            .unwrap();
    assert!((blur_zone.amount - 0.5).abs() < 1e-6);
    assert_eq!(blur_zone.sample_count, 24);
}
