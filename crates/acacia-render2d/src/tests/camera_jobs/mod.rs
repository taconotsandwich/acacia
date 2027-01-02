use acacia_app::RenderLayerMask;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, Entity, Vector2, Vector2Int};
use acacia_ecs::{World, WorldTransform2D};
use acacia_render::camera::AcaciaRenderer2DId;
use acacia_render::{
    CameraClearMode, CameraRenderers, CameraSourceKind, CameraViewport, CurrentRenderCamera, CurrentRenderView,
    KindCameras, RenderOutputDescriptor, RenderViewSpace,
};
use acacia_rhi::Color;
use glam::{Mat4, Quat, Vec2, Vec3};

use super::*;
use crate::camera_selection::{
    ExclusiveCamera2D, Render2DView, RenderCamera2D, active_camera_2d, active_render_camera_2d, camera2d_job,
    render_2d_view,
};
use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
use crate::view_uniform::sprite_view_data;

const BACKGROUND: acacia_core::Color = acacia_core::Color::new(0.25, 0.5, 0.75, 1.0);

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    acacia_zone::engine::install_zones(&mut world);
    world.insert_resource(ScreenSize::new(64, 64));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world
}

fn spawn_camera(world: &mut World, camera: Camera2D, position: Vec2) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, camera);
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(position, 0.0, glam::Vec2::ONE),
    );
    entity
}

fn camera(priority: i32, mode: CameraClearMode) -> Camera2D {
    Camera2D {
        priority,
        clear_mode: mode as u8,
        clear_color: BACKGROUND,
        viewport: [0.5, 0.0, 0.5, 1.0],
        ..Default::default()
    }
}

fn render_camera(entity: Entity, camera: Camera2D) -> RenderCamera2D {
    RenderCamera2D {
        entity,
        camera,
        transform: WorldTransform2D::default(),
    }
}

fn output(world: &mut World, camera: &RenderCamera2D, is_main: bool, first: bool) -> RenderOutputDescriptor {
    acacia_zone::engine::prepare_zones(world);
    let target =
        acacia_render::render_texture_asset::resolve_camera_target(world, camera.camera.target_texture()).handle_bits();
    let settings = Render2DSettings::from_world(world);
    let view = sprite_view_data(camera, &ScreenSize::new(64, 64), &settings, target).0;
    camera2d_render_output(world, camera, is_main, first, view)
}

fn background() -> Color {
    Color {
        r: 0.25,
        g: 0.5,
        b: 0.75,
        a: 1.0,
    }
}

#[test]
fn camera2d_jobs_run_in_ascending_priority_with_the_active_camera_last() {
    let mut world = world();
    let mut spawn = |priority| spawn_camera(&mut world, camera(priority, CameraClearMode::SolidColor), Vec2::ZERO);
    let high = spawn(1);
    let low_first = spawn(0);
    let low_second = spawn(0);
    let high_second = spawn(1);

    let jobs: Vec<Entity> = camera_2d_render_jobs(&world).iter().map(|job| job.entity).collect();

    assert_eq!(jobs, vec![low_second, low_first, high_second, high]);
    assert_eq!(active_render_camera_2d(&world).map(|camera| camera.entity), Some(high));
}

#[test]
fn camera2d_jobs_skip_disabled_inactive_and_untransformed_cameras() {
    let mut world = world();
    let drawn = spawn_camera(&mut world, Camera2D::default(), Vec2::ZERO);
    let disabled = spawn_camera(&mut world, Camera2D::default(), Vec2::ZERO);
    world.set_component_enabled::<Camera2D>(disabled, false);
    let inactive = spawn_camera(&mut world, Camera2D::default(), Vec2::ZERO);
    world.set_active(inactive, false);
    let untransformed = world.spawn();
    world.add_component(untransformed, Camera2D::default());

    let jobs: Vec<Entity> = camera_2d_render_jobs(&world).iter().map(|job| job.entity).collect();

    assert_eq!(jobs, vec![drawn]);
}

#[test]
fn the_first_clearing_camera2d_clears_the_whole_target_and_names_its_renderer() {
    let mut world = world();
    let renderer = AssetId::from_stable_name("camera_jobs.renderer2d");
    let mut authored = camera(0, CameraClearMode::SolidColor);
    authored.renderer = AcaciaRenderer2DId(renderer);
    let entity = spawn_camera(&mut world, authored, Vec2::ZERO);
    let job = render_camera(entity, authored);
    let view = sprite_view_data(
        &job,
        &ScreenSize::new(64, 64),
        &Render2DSettings::from_ppu(PixelsPerUnit::new(1.0)),
        None,
    )
    .0;
    acacia_zone::engine::prepare_zones(&mut world);
    let expected_query = acacia_zone::ZoneQuery::Query2D(
        acacia_zone::engine::query_zones_2d(&world, Vec2::ZERO, acacia_zone::ZoneLayerMask::ALL).unwrap(),
    );

    assert_eq!(
        camera2d_render_output(&world, &job, true, true, view),
        RenderOutputDescriptor::new(Some(entity), Some(view))
            .with_is_main_camera(true)
            .with_viewport(CameraViewport::FULL)
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_color_clear(Some(background()))
            .with_clear_depth(true)
            .with_draws_sky(false)
            .with_environment_effects(acacia_render::camera::EnvironmentEffects::NONE)
            .with_pre_exposure(1.0)
            .with_target_texture(None)
            .with_renderer(Some(renderer))
            .with_kind(Some(CameraSourceKind::Camera2D))
            .with_culling_mask(RenderLayerMask::ALL)
            .with_zone_query(Some(expected_query))
            .with_zone_anchor(None)
            .with_capture(false)
    );
}

#[test]
fn later_or_non_clearing_camera2ds_render_in_their_own_viewport() {
    let mut world = world();
    for (mode, first, color_clear, clear_depth) in [
        (CameraClearMode::SolidColor, false, Some(background()), true),
        (CameraClearMode::DepthOnly, true, None, true),
        (CameraClearMode::DontClear, true, None, false),
    ] {
        let authored = camera(0, mode);
        let entity = spawn_camera(&mut world, authored, Vec2::ZERO);
        let output = output(&mut world, &render_camera(entity, authored), false, first);

        assert_eq!(output.viewport(), authored.viewport().sanitized(), "{mode:?}");
        assert_eq!(output.clear_mode(), mode, "{mode:?}");
        assert_eq!(output.color_clear(), color_clear, "{mode:?}");
        assert_eq!(output.clear_depth(), clear_depth, "{mode:?}");
        assert!(!output.is_main_camera(), "{mode:?}");
        assert_eq!(output.renderer(), None, "{mode:?}");
    }
}

#[test]
fn a_skybox_camera2d_clears_with_its_background() {
    let mut world = world();
    let authored = camera(0, CameraClearMode::Sky);
    let entity = spawn_camera(&mut world, authored, Vec2::ZERO);

    let output = output(&mut world, &render_camera(entity, authored), true, true);

    assert_eq!(output.clear_mode(), CameraClearMode::SolidColor);
    assert_eq!(output.color_clear(), Some(background()));
    assert_eq!(output.viewport(), CameraViewport::FULL);
    assert!(!output.draws_sky());
}

#[test]
fn the_2d_layer_draws_from_the_view_of_the_output_being_rendered() {
    let mut world = world();
    let rendered = spawn_camera(&mut world, camera(0, CameraClearMode::SolidColor), Vec2::new(10.0, 0.0));
    let active = spawn_camera(&mut world, camera(1, CameraClearMode::SolidColor), Vec2::ZERO);
    let view_projection = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    world.insert_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World3D,
        view_projection,
        Quat::IDENTITY,
        None,
    ));
    let current = |entity, kind| CurrentRenderCamera {
        entity,
        is_main: false,
        target_texture: None,
        kind,
        culling_mask: 0b10,
    };
    let view = |world: &World| match render_2d_view(world) {
        Some(Render2DView::Camera2D(camera)) => Some(Ok((camera.entity, camera.transform.position()))),
        Some(Render2DView::World3D {
            culling_mask,
            view_projection,
            ..
        }) => Some(Err((culling_mask, view_projection))),
        None => None,
    };

    let camera3d = world.spawn();
    world.insert_resource(current(Some(rendered), Some(CameraSourceKind::Camera2D)));
    assert_eq!(view(&world), Some(Ok((rendered, Vector2::new(10.0, 0.0)))));
    let cameras = KindCameras::new(|_| Vec::new(), |_, _, _| {});
    // No `Camera2D` renders a job of its own among `Camera3D` jobs, so the
    // active one draws its layer over every other output, as it does where
    // `Camera2D` is the only kind that renders its cameras.
    for registered in [&[][..], &[CameraSourceKind::Camera2D], &[CameraSourceKind::Camera3D]] {
        let mut renderers = CameraRenderers::default();
        for &kind in registered {
            renderers.register_kind_cameras(kind, cameras);
        }
        world.insert_resource(renderers);
        world.insert_resource(current(Some(camera3d), Some(CameraSourceKind::Camera3D)));
        assert_eq!(view(&world), Some(Ok((active, Vector2::ZERO))), "{registered:?}");
        world.insert_resource(current(None, None));
        assert_eq!(view(&world), Some(Ok((active, Vector2::ZERO))), "{registered:?}");
    }
    // Each `Camera2D` renders in its own job among the `Camera3D` jobs, so a
    // 3D camera sees the sprites in its world and an output with no camera
    // draws no 2D layer.
    world
        .resource_mut::<CameraRenderers>()
        .register_kind_cameras(CameraSourceKind::Camera2D, cameras);
    world.insert_resource(current(Some(camera3d), Some(CameraSourceKind::Camera3D)));
    assert_eq!(view(&world), Some(Err((0b10, view_projection))));
    world.insert_resource(current(None, None));
    assert_eq!(view(&world), None);
}

#[test]
fn camera2d_cameras_list_each_job_with_its_priority_in_render_order_the_last_main() {
    let mut world = world();
    let high = spawn_camera(&mut world, camera(1, CameraClearMode::SolidColor), Vec2::ZERO);
    let low = spawn_camera(&mut world, camera(-2, CameraClearMode::SolidColor), Vec2::ZERO);

    let cameras: Vec<_> = camera2d_cameras(&world)
        .into_iter()
        .map(|(priority, output)| (priority, output.camera_entity(), output.is_main_camera()))
        .collect();

    assert_eq!(cameras, [(-2, Some(low), false), (1, Some(high), true)]);
}

#[test]
fn only_an_exclusive_camera2d_renders_or_is_active() {
    let mut world = world();
    let named = spawn_camera(&mut world, camera(0, CameraClearMode::SolidColor), Vec2::new(10.0, 0.0));
    let outranking = spawn_camera(&mut world, camera(1, CameraClearMode::SolidColor), Vec2::ZERO);
    world.insert_resource(ExclusiveCamera2D(named));

    let jobs: Vec<Entity> = camera_2d_render_jobs(&world).iter().map(|job| job.entity).collect();
    assert_eq!(jobs, vec![named]);
    assert_eq!(active_camera_2d(&world).map(|(entity, _)| entity), Some(named));
    assert_eq!(active_render_camera_2d(&world).map(|camera| camera.entity), Some(named));
    assert_eq!(camera2d_job(&world, outranking), None);
}

#[test]
fn a_3d_view_draws_its_world_sprites_when_the_exclusive_camera2d_cannot_render() {
    let mut world = world();
    spawn_camera(&mut world, camera(1, CameraClearMode::SolidColor), Vec2::ZERO);
    let named = spawn_camera(&mut world, camera(0, CameraClearMode::SolidColor), Vec2::ZERO);
    world.set_component_enabled::<Camera2D>(named, false);
    world.insert_resource(ExclusiveCamera2D(named));
    let view_projection = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    world.insert_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World3D,
        view_projection,
        Quat::IDENTITY,
        None,
    ));
    let camera3d = world.spawn();
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera3d),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera3D),
        culling_mask: 0b10,
    });

    assert!(camera_2d_render_jobs(&world).is_empty());
    assert_eq!(active_render_camera_2d(&world), None);
    assert!(matches!(
        render_2d_view(&world),
        Some(Render2DView::World3D {
            culling_mask: 0b10,
            view_projection: drawn,
            ..
        }) if drawn == view_projection
    ));
}

#[test]
fn a_camera2d_with_a_target_texture_renders_into_it() {
    let mut world = world();
    let authored = Camera2D {
        target_texture: texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(7)),
        ..camera(0, CameraClearMode::SolidColor)
    };
    let entity = spawn_camera(&mut world, authored, Vec2::ZERO);

    let output = output(&mut world, &render_camera(entity, authored), true, true);

    assert_eq!(output.target_texture(), Some(7));
    assert_eq!(output.view().map(|view| view.target_texture), Some(Some(7)));
}

#[test]
fn camera2d_with_unready_target_is_omitted_from_jobs_and_viewports() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::SpritePlugin);
    let mut targets = acacia_gpu::RuntimeRenderTextureRegistry::new();
    let r32 = targets
        .create(16, 16, acacia_gpu::TextureFormat::R32Float)
        .expect("r32f target");
    app.world.insert_resource(targets);

    let ready = spawn_camera(&mut app.world, Camera2D::default(), Vec2::ZERO);
    let unloaded = spawn_camera(
        &mut app.world,
        Camera2D::default()
            .with_target_texture(texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new())))
            .unwrap(),
        Vec2::ZERO,
    );
    let r32_cam = spawn_camera(
        &mut app.world,
        Camera2D::default()
            .with_target_texture(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
                r32.value(),
            )))
            .unwrap(),
        Vec2::ZERO,
    );

    let jobs: Vec<Entity> = camera_2d_render_jobs(&app.world).iter().map(|job| job.entity).collect();
    assert_eq!(jobs, vec![ready]);

    let mut viewports = std::collections::HashMap::new();
    acacia_render::collect_camera_viewports(&app.world, &mut viewports);
    assert!(viewports.contains_key(&ready));
    assert!(!viewports.contains_key(&unloaded));
    assert!(!viewports.contains_key(&r32_cam));
}

#[test]
fn each_camera2d_output_carries_its_zone_query_and_layers() {
    let mut world = world();
    let position = Vec2::new(3.0, -4.0);
    let entity = spawn_camera(
        &mut world,
        Camera2D {
            zone_layers: 0b1010,
            ..Default::default()
        },
        position,
    );
    let jobs = camera_2d_render_jobs(&world);
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].entity, entity);
    let output = output(&mut world, &jobs[0], true, true);
    let expected = acacia_zone::ZoneQuery::Query2D(
        acacia_zone::engine::query_zones_2d(&world, position, acacia_zone::ZoneLayerMask::new(0b1010)).unwrap(),
    );
    assert_eq!(output.zone_query(), Some(&expected));
    assert_eq!(output.zone_anchor(), None);
}

#[test]
fn camera2d_zone_anchor_selects_anchor_transform_and_falls_back_when_invalid() {
    let mut world = world();
    let anchor = world.spawn();
    world.add_component(
        anchor,
        acacia_ecs::engine::world_transform_2d(Vec2::new(25.0, -8.0), 0.0, glam::Vec2::ONE),
    );
    let _entity = spawn_camera(
        &mut world,
        Camera2D {
            zone_layers: 0b0101,
            zone_anchor: Some(anchor),
            ..Default::default()
        },
        Vec2::new(1.0, 2.0),
    );
    let job = camera_2d_render_jobs(&world)[0];
    let out_anchored = output(&mut world, &job, true, true);
    let expected_anchored = acacia_zone::ZoneQuery::Query2D(
        acacia_zone::engine::query_zones_2d(&world, Vec2::new(25.0, -8.0), acacia_zone::ZoneLayerMask::new(0b0101))
            .unwrap(),
    );
    assert_eq!(out_anchored.zone_query(), Some(&expected_anchored));
    assert_eq!(out_anchored.zone_anchor(), Some(anchor));

    // Inactive anchor falls back to camera transform and leaves zone_anchor None.
    world.set_active(anchor, false);
    let job = camera_2d_render_jobs(&world)[0];
    let out_fallback = output(&mut world, &job, true, true);
    let expected_fallback = acacia_zone::ZoneQuery::Query2D(
        acacia_zone::engine::query_zones_2d(&world, Vec2::new(1.0, 2.0), acacia_zone::ZoneLayerMask::new(0b0101))
            .unwrap(),
    );
    assert_eq!(out_fallback.zone_query(), Some(&expected_fallback));
    assert_eq!(out_fallback.zone_anchor(), None);
}

#[test]
fn camera2d_viewports_are_available_without_ui_images() {
    let mut app = acacia_app::App::new();
    app.add_plugin(crate::SpritePlugin);
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D {
            viewport: [0.5, 0.0, 0.5, 1.0],
            ..Default::default()
        },
    );
    let mut viewports = std::collections::HashMap::new();
    acacia_render::collect_camera_viewports(&app.world, &mut viewports);
    assert_eq!(
        viewports.get(&camera),
        Some(&acacia_render::CameraViewport {
            x: 0.5,
            width: 0.5,
            ..acacia_render::CameraViewport::FULL
        })
    );
    assert!(acacia_render::is_camera_target(&app.world, camera));
}

#[test]
fn prepare_render2d_output_adds_live_sprites_to_frame_total() {
    use acacia_core::Rect;
    use acacia_ecs::RenderLayers;
    use acacia_loader::Handle;

    use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
    use crate::parallax::ParallaxOffset;
    use crate::renderer::SpriteRenderer;
    use crate::sort::{IsometricSort, YSort};
    use crate::sprite_asset::{SpriteAlphaEncoding, TextureAtlas};

    let mut world = world();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<ParallaxOffset>("ParallaxOffset");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<YSort>("YSort");
    world.register_component::<IsometricSort>("IsometricSort");

    let cam = spawn_camera(&mut world, Camera2D::default(), Vec2::ZERO);
    let job = camera2d_job(&world, cam).expect("camera2d job");

    let atlas_handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas_handle);
    acacia_loader::engine::handle_set_loaded(
        &atlas_handle,
        TextureAtlas {
            width: 32,
            height: 32,
            alpha_mode: SpriteAlphaEncoding::Premultiplied,
            ..Default::default()
        },
    );
    let sprite_handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sprite_handle);
    acacia_loader::engine::handle_set_loaded(
        &sprite_handle,
        crate::engine::sprite_from_atlas(
            atlas_handle,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );
    for _ in 0..2 {
        let e = world.spawn();
        world.add_component(e, crate::engine::sprite_renderer_from_handle(sprite_handle.clone()));
        world.add_component(e, WorldTransform2D::default());
    }

    let mut table = SpriteGpuTable::new();
    let mut atlases = SpriteAtlasIndex::new();
    let mut normals = SpriteNormalIndex::new();
    table.sync_cpu(&mut world, &mut atlases, &mut normals, true);
    assert_eq!(table.live_count_for_mask(u32::MAX), 2);

    world.insert_resource(CurrentRenderCamera {
        entity: Some(cam),
        is_main: true,
        target_texture: None,
        kind: Some(CameraSourceKind::Camera2D),
        culling_mask: u32::MAX,
    });
    world.insert_resource(PreparedRender2DView(Some((Render2DView::Camera2D(job), false))));
    world.insert_resource(table);
    world.insert_resource(SpritePreparedFrame {
        sprites: Vec::new(),
        atlases: Vec::new(),
        frame_sprites: 3,
    });

    prepare_render2d_output(&mut world);

    assert_eq!(world.get_resource::<SpritePreparedFrame>().unwrap().frame_sprites, 5);
}

#[test]
fn pixel_perfect_viewport_camera_sets_render_extent_exact_letterbox_pixels_and_clears_target() {
    let mut world = world();
    world.insert_resource(ScreenSize::new(1366, 768));
    let authored = Camera2D::default()
        .with_scaling_mode(crate::PixelScalingMode::PixelPerfectViewport)
        .with_reference_resolution(Vector2Int::new(320, 180))
        .expect("valid reference resolution")
        .with_framing_mode(crate::PixelFramingMode::Letterbox)
        .with_clear_color(BACKGROUND);
    let entity = spawn_camera(&mut world, authored, Vec2::ZERO);
    let job = render_camera(entity, authored);
    acacia_zone::engine::prepare_zones(&mut world);
    let settings = Render2DSettings::from_world(&world);
    let view = sprite_view_data(&job, &ScreenSize::new(1366, 768), &settings, None).0;

    let first_out = camera2d_render_output(&world, &job, true, true, view);
    assert_eq!(first_out.render_extent(), Some((320, 180)));
    assert_eq!(
        first_out.viewport_pixels(),
        Some(acacia_render::CameraViewportPixels {
            x: 43,
            y: 24,
            width: 1280,
            height: 720,
        })
    );
    assert!(first_out.clears_target());

    let second_out = camera2d_render_output(&world, &job, false, false, view);
    assert_eq!(second_out.render_extent(), Some((320, 180)));
    assert!(!second_out.clears_target());
}

#[test]
fn camera2d_render_output_inherits_project_default_upscale_filter_and_respects_override() {
    use crate::camera2d::{PixelPerfectDefaults, PixelSnapMode, PixelUpscaleFilter};
    use acacia_render::engine::OutputUpscaleFilter;

    let mut world = world();
    world.insert_resource(ScreenSize::new(640, 360));
    world.insert_resource(PixelPerfectDefaults {
        pixel_snap_mode: PixelSnapMode::None,
        upscale_filter: PixelUpscaleFilter::SharpBilinear,
    });
    let base = Camera2D::default()
        .with_scaling_mode(crate::PixelScalingMode::PixelPerfectViewport)
        .with_reference_resolution(Vector2Int::new(320, 180))
        .expect("valid reference resolution");
    let inherited_entity = spawn_camera(&mut world, base, Vec2::ZERO);
    let override_cam = base.with_upscale_filter(Some(PixelUpscaleFilter::Nearest));
    let override_entity = spawn_camera(&mut world, override_cam, Vec2::ZERO);
    acacia_zone::engine::prepare_zones(&mut world);
    let settings = Render2DSettings::from_world(&world);

    let inherited_job = render_camera(inherited_entity, base);
    let inherited_view = sprite_view_data(&inherited_job, &ScreenSize::new(640, 360), &settings, None).0;
    let inherited_out = camera2d_render_output(&world, &inherited_job, true, true, inherited_view);
    assert_eq!(inherited_out.upscale_filter(), OutputUpscaleFilter::SharpBilinear);

    let override_job = render_camera(override_entity, override_cam);
    let override_view = sprite_view_data(&override_job, &ScreenSize::new(640, 360), &settings, None).0;
    let override_out = camera2d_render_output(&world, &override_job, false, false, override_view);
    assert_eq!(override_out.upscale_filter(), OutputUpscaleFilter::Nearest);
}
