use acacia_app::{App, RenderLayerMask};
use acacia_core::Color as CoreColor;
use acacia_core::{Vector2, Vector3};
use acacia_ecs::World;
use acacia_gizmos::{GizmoConfigStore, GizmoDepthMode, GizmoRenderFrame, Gizmos2D, Gizmos3D};
use acacia_gpu::GpuTextureId;
use glam::camera::rh::proj::directx::orthographic;
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::camera::{
    CameraClearMode, CurrentRenderCamera, CurrentRenderCameraOutput, CurrentRenderView, RenderViewSpace,
};
use crate::debug::compiled_pass_names;
use crate::graph::RhiRenderGraph;
use crate::plugin::RenderCorePlugin;
use crate::reactive::REACTIVE;
use crate::target_settings::RenderTargetSettings;

use super::feature::{
    IMMEDIATE_OVERLAY_FEATURE_ID, batch_2d_for_mask, depth_batches_for_camera, labels_2d_for_mask,
    overlay_batch_for_camera, overlay_labels_for_camera, world_view_projection,
};
use super::{AcaciaImmediateDepthFeature, AcaciaImmediateOverlayFeature};

fn world_view(space: RenderViewSpace) -> CurrentRenderView {
    CurrentRenderView::new(None, space, Mat4::IDENTITY, Quat::IDENTITY, None)
}

fn camera_output(pre_exposure: f32) -> CurrentRenderCameraOutput {
    CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_sky: false,
        environment_effects: crate::camera::EnvironmentEffects::ALL,
        pre_exposure,
        capture: false,
        motion_vectors: false,
        jitters: false,
    }
}

fn collect_frame(g2: &Gizmos2D, g3: &Gizmos3D) -> GizmoRenderFrame {
    let mut frame = GizmoRenderFrame::default();
    let cfg = GizmoConfigStore::new();
    acacia_gizmos::engine::collect_gizmos_2d(g2, &cfg, &mut frame.batch_2d);
    acacia_gizmos::engine::collect_gizmos_3d(g3, &cfg, &mut frame.batch_3d);
    frame
}

#[test]
fn features_register_on_opposite_sides_of_presentation() {
    let mut world = World::new();
    world.insert_resource(world_view(RenderViewSpace::World3D));
    world.insert_resource(RenderTargetSettings::default());
    let mut g3 = Gizmos3D::new();
    g3.line(Vector3::ZERO, Vector3::UNIT_X, CoreColor::WHITE);
    g3.with_depth_mode(GizmoDepthMode::Overlay)
        .line(Vector3::ZERO, Vector3::UNIT_Y, CoreColor::WHITE);
    world.insert_resource(collect_frame(&Gizmos2D::new(), &g3));

    let mut graph = RhiRenderGraph::new(128, 128);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
        builder.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });
    graph.add_pass("diffusion", |builder| {
        builder.read("hdr");
        builder.write_color("sss_hdr", acacia_rhi::TextureFormat::Rgba16Float);
        builder.publish_scene_color("sss_hdr");
    });
    crate::engine::run_feature_passes(&AcaciaImmediateDepthFeature, &mut graph, &world);
    graph.add_pass("tonemap", |builder| {
        builder.read_scene_color();
        builder.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |builder| {
        builder.read("ldr");
        builder.write_to("swapchain");
    });
    crate::engine::run_feature_passes(&AcaciaImmediateOverlayFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("immediate graph should compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        vec![
            "scene",
            "diffusion",
            "immediate_depth",
            "tonemap",
            "composite",
            "immediate_overlay",
        ]
    );
}

#[test]
fn depth_feature_draws_vertex_colours_as_authored_under_any_exposure() {
    let mut world = World::new();
    world.insert_resource(world_view(RenderViewSpace::World3D));
    world.insert_resource(RenderTargetSettings::default());
    world.insert_resource(camera_output(0.25));
    let mut g3 = Gizmos3D::new();
    let line_c = CoreColor::new(0.25, 0.5, 0.75, 0.75);
    let tri_c = CoreColor::new(1.0, 0.0, 0.25, 0.5);
    g3.line(Vector3::ZERO, Vector3::UNIT_X, line_c);
    g3.triangle(Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, tri_c);
    world.insert_resource(collect_frame(&Gizmos2D::new(), &g3));

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
        builder.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });
    let pass_count = graph.pass_count();

    crate::engine::run_feature_passes(&AcaciaImmediateDepthFeature, &mut graph, &world);

    assert_eq!(graph.pass_count(), pass_count + 1);
    let (visible, occluded) = depth_batches_for_camera(&world).expect("depth batch should be prepared");
    assert!(occluded.segments.is_empty());
    assert_eq!(visible.segments.len(), 1);
    assert_eq!(visible.segments[0].color, line_c.to_linear().to_array());
    assert_eq!(visible.triangles.len(), 1);
    assert_eq!(visible.triangles[0].color, tri_c.to_linear().to_array());
}

#[test]
fn gizmo_render_frame_splits_occluded_and_filters_by_camera_mask() {
    let mut world = World::new();
    world.insert_resource(world_view(RenderViewSpace::World3D));
    world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: true,
        target_texture: None,
        kind: None,
        culling_mask: 0b0010,
    });
    let mut g3 = Gizmos3D::new();
    {
        let mut g3 = g3.with_layer_mask(RenderLayerMask::new(0b0010));
        let mut g3 = g3.with_depth_mode(GizmoDepthMode::Occluded(0.3));
        g3.line(Vector3::ZERO, Vector3::UNIT_X, CoreColor::RED);
        let mut g3 = g3.with_depth_mode(GizmoDepthMode::Overlay);
        g3.line(Vector3::ZERO, Vector3::UNIT_Y, CoreColor::GREEN);
    }
    {
        let mut g3 = g3.with_layer_mask(RenderLayerMask::new(0b0001));
        g3.line(Vector3::ZERO, Vector3::UNIT_Z, CoreColor::BLUE);
    }
    let mut g2 = Gizmos2D::new();
    {
        let mut g2 = g2.with_layer_mask(RenderLayerMask::new(0b0010));
        g2.line(Vector2::ZERO, Vector2::UNIT_X, CoreColor::WHITE);
    }
    world.insert_resource(collect_frame(&g2, &g3));

    let (vis, occ) = depth_batches_for_camera(&world).expect("depth batches");
    assert_eq!(vis.segments.len(), 1);
    assert_eq!(occ.segments.len(), 1);
    let overlay3 = overlay_batch_for_camera(&world, RenderViewSpace::World3D).expect("3d overlay");
    assert_eq!(overlay3.segments.len(), 1);
    let overlay2 = overlay_batch_for_camera(&world, RenderViewSpace::World2D).expect("2d overlay");
    assert_eq!(
        overlay2.segments.len(),
        2,
        "2D overlay includes batch_2d plus overlay-tagged batch_3d, excluding depth-tested 3D"
    );
}

#[test]
fn a_jittered_view_marks_what_its_depth_tested_primitives_cover_reactive() {
    for jitters in [false, true] {
        let mut world = World::new();
        world.insert_resource(world_view(RenderViewSpace::World3D));
        world.insert_resource(RenderTargetSettings::default());
        world.insert_resource(CurrentRenderCameraOutput {
            jitters,
            ..camera_output(1.0)
        });
        let mut g3 = Gizmos3D::new();
        g3.triangle(Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, CoreColor::WHITE);
        world.insert_resource(collect_frame(&Gizmos2D::new(), &g3));

        let mut graph = RhiRenderGraph::new(64, 64);
        graph.add_pass("scene", |builder| {
            builder.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
            builder.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
        });
        crate::engine::run_feature_passes(&AcaciaImmediateDepthFeature, &mut graph, &world);
        assert_eq!(graph.has_resource(REACTIVE), jitters, "jitters {jitters}");

        let reactive = graph.has_resource(REACTIVE);
        graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
        graph.add_pass("resolve", |builder| {
            builder.read("hdr");
            if reactive {
                builder.read(REACTIVE);
            }
            builder.write_to("swapchain");
        });
        graph.set_output("swapchain");
        let compiled = graph.compile().expect("immediate graph should compile");
        assert_eq!(
            compiled_pass_names(&graph, &compiled),
            vec!["scene", "immediate_depth", "resolve"]
        );
    }
}

#[test]
fn primitives_are_drawn_without_the_views_jitter() {
    let unjittered = orthographic(-1.0, 1.0, -1.0, 1.0, 0.1, 10.0);
    let mut view = CurrentRenderView::new(None, RenderViewSpace::World3D, unjittered, Quat::IDENTITY, None);
    view.jitter = Vec2::new(0.01, -0.02);
    view.view_projection = view.jitter_projection(unjittered);
    let mut world = World::new();
    world.insert_resource(view);
    assert_ne!(view.view_projection, unjittered);
    assert_eq!(world_view_projection(&world), Some(unjittered.to_cols_array_2d()));
}

#[test]
fn a_2d_view_draws_overlay_primitives_without_the_3d_depth_pass() {
    let mut world = World::new();
    world.insert_resource(world_view(RenderViewSpace::World2D));
    world.insert_resource(RenderTargetSettings::default());
    let mut g2 = Gizmos2D::new();
    g2.line(Vector2::ZERO, Vector2::UNIT_X, CoreColor::WHITE);
    g2.line(Vector2::ZERO, Vector2::UNIT_Y, CoreColor::WHITE);
    let mut g3 = Gizmos3D::new();
    g3.line(Vector3::ZERO, Vector3::UNIT_X, CoreColor::RED);
    g3.with_depth_mode(GizmoDepthMode::Overlay)
        .line(Vector3::ZERO, Vector3::UNIT_Z, CoreColor::GREEN);
    world.insert_resource(collect_frame(&g2, &g3));

    let overlay2 = overlay_batch_for_camera(&world, RenderViewSpace::World2D).expect("2d overlay");
    assert_eq!(
        overlay2.segments.len(),
        3,
        "2D overlay includes both 2D lines and the overlay 3D line, not the depth-tested 3D line"
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
        builder.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    let pass_count = graph.pass_count();

    crate::engine::run_feature_passes(&AcaciaImmediateDepthFeature, &mut graph, &world);
    assert_eq!(graph.pass_count(), pass_count);
    crate::engine::run_feature_passes(&AcaciaImmediateOverlayFeature, &mut graph, &world);
    assert_eq!(graph.pass_count(), pass_count + 1);
}

#[test]
fn render_core_clears_immediate_primitives_after_frame() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    {
        let mut g3 = app.world.resource_mut::<Gizmos3D>();
        g3.line(Vector3::ZERO, Vector3::UNIT_X, CoreColor::WHITE);
        g3.with_depth_mode(GizmoDepthMode::Overlay).triangle(
            Vector3::ZERO,
            Vector3::UNIT_X,
            Vector3::UNIT_Y,
            CoreColor::WHITE,
        );
        g3.label(Vector3::ZERO, "Tag", CoreColor::WHITE, 12.0);
    }

    app.update();

    let collected = collect_frame(&app.world.resource::<Gizmos2D>(), &app.world.resource::<Gizmos3D>());
    assert!(collected.is_empty());
    assert!(app.world.resource::<GizmoRenderFrame>().is_empty());
}

#[test]
fn gizmo_labels_filter_by_space_and_layer_mask_and_draw_on_top_in_every_view() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: true,
        target_texture: None,
        kind: None,
        culling_mask: 0b0010,
    });

    let mut g2 = Gizmos2D::new();
    {
        let mut s = g2.with_layer_mask(RenderLayerMask::new(0b0010));
        s.label(Vector2::ZERO, "2d-visible", CoreColor::WHITE, 12.0);
    }
    {
        let mut s = g2.with_layer_mask(RenderLayerMask::new(0b0001));
        s.label(Vector2::ZERO, "2d-masked", CoreColor::WHITE, 12.0);
    }

    let mut g3 = Gizmos3D::new();
    {
        let mut s = g3.with_layer_mask(RenderLayerMask::new(0b0010));
        s.label(Vector3::ZERO, "3d-depth", CoreColor::WHITE, 12.0);
        s.with_depth_mode(GizmoDepthMode::Occluded(0.25))
            .label(Vector3::UNIT_X, "3d-occluded", CoreColor::WHITE, 12.0);
        s.with_depth_mode(GizmoDepthMode::Overlay)
            .label(Vector3::UNIT_Y, "3d-overlay", CoreColor::WHITE, 12.0);
    }
    {
        let mut s = g3.with_layer_mask(RenderLayerMask::new(0b0001));
        s.label(Vector3::UNIT_Z, "3d-masked", CoreColor::WHITE, 12.0);
    }
    app.world.insert_resource(collect_frame(&g2, &g3));
    crate::world_text::world_text_prepare_system(&mut app.world);

    let labels_3d = overlay_labels_for_camera(&app.world, RenderViewSpace::World3D);
    assert_eq!(
        labels_3d.len(),
        3,
        "3D overlay must draw DepthTested, Occluded and Overlay 3D labels matching the culling mask"
    );

    let labels_2d = overlay_labels_for_camera(&app.world, RenderViewSpace::World2D);
    assert_eq!(
        labels_2d.len(),
        2,
        "2D overlay must draw 2D labels plus Overlay-tagged 3D labels matching the culling mask"
    );
}

#[test]
fn label_only_gizmo_frame_schedules_immediate_overlay_pass() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.world.insert_resource(world_view(RenderViewSpace::World3D));
    let mut g3 = Gizmos3D::new();
    g3.label(Vector3::ZERO, "Origin", CoreColor::WHITE, 14.0);
    app.world.insert_resource(collect_frame(&Gizmos2D::new(), &g3));
    crate::world_text::world_text_prepare_system(&mut app.world);

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    let pass_count = graph.pass_count();
    crate::engine::run_feature_passes(&AcaciaImmediateOverlayFeature, &mut graph, &app.world);
    assert_eq!(
        graph.pass_count(),
        pass_count + 1,
        "a label-only gizmo frame must schedule the immediate_overlay pass"
    );
}

#[test]
fn gizmo_label_matrix_projects_on_screen_and_rejects_behind_camera() {
    let viewport = crate::CameraViewportPixels {
        x: 0,
        y: 0,
        width: 100,
        height: 80,
    };
    let view = Mat4::from_translation(Vec3::new(0.0, 0.0, -5.0));
    let proj = glam::camera::rh::proj::directx::perspective(std::f32::consts::FRAC_PI_2, 100.0 / 80.0, 0.1, 50.0);
    let vp = proj * view;

    let matrix = crate::world_text::gizmo_label_matrix(Vec3::ZERO, [20.0, 10.0], vp, viewport)
        .expect("in-front anchor must project");
    // Local box center (10, 5) maps to screen center (0, 0) in NDC.
    let center = matrix * glam::Vec4::new(10.0, 5.0, 0.0, 1.0);
    assert!(center.x.abs() < 1e-4, "center x={}", center.x);
    assert!(center.y.abs() < 1e-4, "center y={}", center.y);

    assert!(
        crate::world_text::gizmo_label_matrix(Vec3::new(0.0, 0.0, 10.0), [20.0, 10.0], vp, viewport).is_none(),
        "anchor behind the camera must not project"
    );
    assert!(
        crate::world_text::gizmo_label_matrix(Vec3::new(0.0, 0.0, -100.0), [20.0, 10.0], vp, viewport).is_none(),
        "anchor beyond the far plane must not project"
    );
}

#[test]
fn world3d_overlay_excludes_2d_primitives_and_labels_without_layer_2d_view() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.world.insert_resource(world_view(RenderViewSpace::World3D));
    app.world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: true,
        target_texture: None,
        kind: None,
        culling_mask: 0b0010,
    });

    let mut g2 = Gizmos2D::new();
    {
        let mut s = g2.with_layer_mask(RenderLayerMask::new(0b0010));
        s.line(Vector2::ZERO, Vector2::UNIT_X, CoreColor::WHITE);
        s.marker(
            Vector2::ZERO,
            8.0,
            acacia_gizmos::GizmoMarkerShape::Dot,
            CoreColor::WHITE,
        );
        s.triangle(Vector2::ZERO, Vector2::UNIT_X, Vector2::UNIT_Y, CoreColor::WHITE);
        s.label(Vector2::ZERO, "2d-depth", CoreColor::WHITE, 12.0);
        s.with_depth_mode(GizmoDepthMode::Occluded(0.25))
            .line(Vector2::ZERO, Vector2::UNIT_Y, CoreColor::WHITE);
        let mut ov = s.with_depth_mode(GizmoDepthMode::Overlay);
        ov.line(Vector2::ZERO, Vector2::UNIT_X, CoreColor::RED);
        ov.marker(
            Vector2::UNIT_X,
            8.0,
            acacia_gizmos::GizmoMarkerShape::Square,
            CoreColor::GREEN,
        );
        ov.triangle(Vector2::ZERO, Vector2::UNIT_X, Vector2::UNIT_Y, CoreColor::BLUE);
        ov.label(Vector2::UNIT_Y, "2d-overlay", CoreColor::WHITE, 12.0);
    }
    {
        let mut s = g2.with_layer_mask(RenderLayerMask::new(0b0001));
        let mut ov = s.with_depth_mode(GizmoDepthMode::Overlay);
        ov.line(Vector2::ZERO, Vector2::UNIT_X, CoreColor::WHITE);
        ov.label(Vector2::ZERO, "2d-masked-overlay", CoreColor::WHITE, 12.0);
    }

    app.world.insert_resource(collect_frame(&g2, &Gizmos3D::new()));
    crate::world_text::world_text_prepare_system(&mut app.world);

    assert!(
        depth_batches_for_camera(&app.world).is_none(),
        "batch_2d primitives must not enter the 3D depth pass"
    );
    assert!(
        overlay_batch_for_camera(&app.world, RenderViewSpace::World3D).is_none(),
        "World3D overlay must exclude all batch_2d primitives without a composited Camera2D layer"
    );
    assert!(
        overlay_labels_for_camera(&app.world, RenderViewSpace::World3D).is_empty(),
        "World3D overlay must exclude all 2D labels without a composited Camera2D layer"
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    let pass_count = graph.pass_count();
    crate::engine::run_feature_passes(&AcaciaImmediateOverlayFeature, &mut graph, &app.world);
    assert_eq!(
        graph.pass_count(),
        pass_count,
        "World3D output without a composited 2D layer must not schedule immediate_overlay for batch_2d"
    );

    let overlay2 = overlay_batch_for_camera(&app.world, RenderViewSpace::World2D)
        .expect("World2D overlay must include all unmasked batch_2d");
    assert_eq!(overlay2.segments.len(), 3);
    assert_eq!(overlay2.markers.len(), 2);
    assert_eq!(overlay2.triangles.len(), 2);
    assert_eq!(overlay_labels_for_camera(&app.world, RenderViewSpace::World2D).len(), 2);
}

#[test]
fn world3d_overlay_uses_composited_layer_2d_view_and_culling_mask() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.world.insert_resource(world_view(RenderViewSpace::World3D));
    app.world.insert_resource(CurrentRenderCamera {
        entity: None,
        is_main: true,
        target_texture: None,
        kind: None,
        culling_mask: 0b0001,
    });

    let mut g2 = Gizmos2D::new();
    {
        let mut s = g2.with_layer_mask(RenderLayerMask::new(0b0010));
        s.line(Vector2::ZERO, Vector2::UNIT_X, CoreColor::WHITE);
        s.label(Vector2::ZERO, "2d-default", CoreColor::WHITE, 12.0);
    }
    {
        let mut s = g2.with_layer_mask(RenderLayerMask::new(0b0100));
        s.line(Vector2::ZERO, Vector2::UNIT_Y, CoreColor::RED);
        s.label(Vector2::UNIT_Y, "2d-other-layer", CoreColor::RED, 12.0);
    }

    app.world.insert_resource(collect_frame(&g2, &Gizmos3D::new()));
    crate::world_text::world_text_prepare_system(&mut app.world);

    let matched = batch_2d_for_mask(&app.world, 0b0010).expect("layer mask must match 2D primitive");
    assert_eq!(matched.segments.len(), 1);
    assert_eq!(labels_2d_for_mask(&app.world, 0b0010).len(), 1);
    assert!(batch_2d_for_mask(&app.world, 0b1000).is_none());
    assert!(labels_2d_for_mask(&app.world, 0b1000).is_empty());

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.set_layer_2d_view(Mat4::IDENTITY, crate::CameraViewport::FULL, 0b1000);
    let pass_count = graph.pass_count();
    crate::engine::run_feature_passes(&AcaciaImmediateOverlayFeature, &mut graph, &app.world);
    assert_eq!(
        graph.pass_count(),
        pass_count,
        "composited 2D layer with a non-matching culling mask must not schedule immediate_overlay"
    );

    graph.set_layer_2d_view(Mat4::IDENTITY, crate::CameraViewport::FULL, 0b0010);
    crate::engine::run_feature_passes(&AcaciaImmediateOverlayFeature, &mut graph, &app.world);
    assert_eq!(
        graph.pass_count(),
        pass_count + 1,
        "composited 2D layer with a matching culling mask must schedule immediate_overlay for default-mode batch_2d"
    );

    graph.clear();
    assert!(
        graph.layer_2d_view().is_none(),
        "clearing the render graph must reset layer_2d_view"
    );
}

#[test]
fn render_core_registers_immediate_overlay_on_camera2d_pipelines() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);

    app.world
        .resource_mut::<crate::CameraRenderers>()
        .insert_kind(crate::CameraSourceKind::Camera2D, crate::AcaciaRenderer::new());
    {
        let renderers = app.world.resource::<crate::CameraRenderers>();
        let camera2d = renderers
            .kind_renderer(crate::CameraSourceKind::Camera2D)
            .expect("Camera2D renderer must exist");
        let count = camera2d
            .feature_info()
            .iter()
            .filter(|info| info.id == IMMEDIATE_OVERLAY_FEATURE_ID)
            .count();
        assert_eq!(count, 1, "Camera2D renderer must include immediate_overlay once");
    }

    let mut existing = crate::AcaciaRenderer::new();
    existing.add_feature(Box::new(AcaciaImmediateOverlayFeature));
    app.world
        .resource_mut::<crate::CameraRenderers>()
        .insert_kind(crate::CameraSourceKind::Camera2D, existing);
    let renderers = app.world.resource::<crate::CameraRenderers>();
    let camera2d = renderers
        .kind_renderer(crate::CameraSourceKind::Camera2D)
        .expect("Camera2D renderer must exist");
    let count = camera2d
        .feature_info()
        .iter()
        .filter(|info| info.id == IMMEDIATE_OVERLAY_FEATURE_ID)
        .count();
    assert_eq!(
        count, 1,
        "Camera2D kind initializer must not duplicate an existing immediate_overlay feature"
    );
}
