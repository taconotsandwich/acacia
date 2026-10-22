use acacia_app::App;
use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use glam::{Mat4, Quat};

use crate::camera::{
    CameraClearMode, CurrentRenderCameraOutput, CurrentRenderView, RenderViewSpace,
};
use crate::debug::compiled_pass_names;
use crate::feature::RenderFeature;
use crate::graph::RenderGraph;
use crate::plugin::RenderCorePlugin;
use crate::target_settings::RenderTargetSettings;

use super::feature::depth_batch_for_camera;
use super::{
    ImmediateDepthFeature, ImmediateDrawLayer, ImmediateDrawQueue, ImmediateOverlayFeature,
    ImmediateVertex,
};

fn world_view(space: RenderViewSpace) -> CurrentRenderView {
    CurrentRenderView {
        entity: None,
        space,
        view_projection: Mat4::IDENTITY,
        camera_rotation: Quat::IDENTITY,
        target_texture: None,
    }
}

fn camera_output(exposure_multiplier: f32) -> CurrentRenderCameraOutput {
    CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_sky: false,
        environment_effects: crate::camera::EnvironmentEffects::ALL,
        exposure_multiplier,
        capture: false,
    }
}

#[test]
fn vertex_layout_matches_gpu_stream() {
    assert_eq!(std::mem::size_of::<ImmediateVertex>(), 28);
    assert_eq!(std::mem::align_of::<ImmediateVertex>(), 4);
}

#[test]
fn depth_and_overlay_batches_are_isolated() {
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([0.0; 3], [1.0, 0.0, 0.0], [1.0; 4]);
    queue.push_overlay_line([0.0; 3], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 1.0]);
    queue.push_triangle(
        [0.0; 3],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0, 0.5],
    );
    queue.push_overlay_triangle(
        [0.0; 3],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0, 0.5],
    );

    let depth = queue.batch(ImmediateDrawLayer::DepthTested);
    let overlay = queue.batch(ImmediateDrawLayer::Overlay);
    assert_eq!(depth.line_count(), 1);
    assert_eq!(depth.triangle_count(), 1);
    assert_eq!(overlay.line_count(), 1);
    assert_eq!(overlay.triangle_count(), 1);
    assert_eq!(queue.vertex_count(), 10);
    assert_eq!(queue.line_count(), 2);
    assert_eq!(queue.triangle_count(), 2);
}

#[test]
fn clear_removes_every_layer_and_topology() {
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([0.0; 3], [1.0, 0.0, 0.0], [1.0; 4]);
    queue.push_overlay_triangle([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0; 4]);

    queue.clear();

    assert!(queue.is_empty());
    assert!(queue.batch(ImmediateDrawLayer::DepthTested).is_empty());
    assert!(queue.batch(ImmediateDrawLayer::Overlay).is_empty());
}

#[test]
fn features_register_on_opposite_sides_of_presentation() {
    let mut world = World::new();
    world.insert_resource(world_view(RenderViewSpace::World3D));
    world.insert_resource(RenderTargetSettings::default());
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([0.0; 3], [1.0, 0.0, 0.0], [1.0; 4]);
    queue.push_overlay_line([0.0; 3], [0.0, 1.0, 0.0], [1.0; 4]);
    world.insert_resource(queue);

    let mut graph = RenderGraph::new(128, 128);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
        builder.write_depth("depth", acacia_gpu::TextureFormat::Depth32Float);
    });
    ImmediateDepthFeature.build(&mut graph, &world);
    graph.add_pass("tonemap", |builder| {
        builder.read("hdr");
        builder.write_color("ldr", acacia_gpu::TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("composite", |builder| {
        builder.read("ldr");
        builder.write_to("swapchain");
    });
    ImmediateOverlayFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("immediate graph should compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        vec![
            "scene",
            "immediate_depth",
            "tonemap",
            "composite",
            "immediate_overlay",
        ]
    );
}

#[test]
fn depth_feature_compensates_vertex_rgb_for_camera_exposure() {
    let mut world = World::new();
    world.insert_resource(world_view(RenderViewSpace::World3D));
    world.insert_resource(RenderTargetSettings::default());
    world.insert_resource(camera_output(0.25));
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([0.0; 3], [1.0, 0.0, 0.0], [0.25, 0.5, 0.75, 0.75]);
    queue.push_triangle(
        [0.0; 3],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.25, 0.5],
    );
    world.insert_resource(queue);

    let mut graph = RenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
        builder.write_depth("depth", acacia_gpu::TextureFormat::Depth32Float);
    });
    let pass_count = graph.pass_count();

    ImmediateDepthFeature.build(&mut graph, &world);

    assert_eq!(graph.pass_count(), pass_count + 1);
    let batch = depth_batch_for_camera(&world).expect("depth batch should be prepared");
    assert_eq!(
        batch
            .line_vertices()
            .iter()
            .map(|vertex| vertex.color)
            .collect::<Vec<_>>(),
        vec![[1.0, 2.0, 3.0, 0.75]; 2]
    );
    assert_eq!(
        batch
            .triangle_vertices()
            .iter()
            .map(|vertex| vertex.color)
            .collect::<Vec<_>>(),
        vec![[4.0, 0.0, 1.0, 0.5]; 3]
    );
}

#[test]
fn depth_exposure_compensation_ignores_unusable_multipliers() {
    let mut world = World::new();
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([0.0; 3], [1.0, 0.0, 0.0], [0.25, 0.5, 0.75, 0.5]);
    world.insert_resource(queue);
    let original = world
        .resource::<ImmediateDrawQueue>()
        .batch(ImmediateDrawLayer::DepthTested)
        .clone();

    for exposure_multiplier in [0.0, -0.25, f32::NAN] {
        world.insert_resource(camera_output(exposure_multiplier));

        assert_eq!(
            depth_batch_for_camera(&world).expect("depth batch should be prepared"),
            original,
            "multiplier {exposure_multiplier:?} should leave colors unchanged"
        );
    }
}

#[test]
fn a_2d_view_draws_overlay_primitives_without_the_3d_depth_pass() {
    let mut world = World::new();
    world.insert_resource(world_view(RenderViewSpace::World2D));
    world.insert_resource(RenderTargetSettings::default());
    let mut queue = ImmediateDrawQueue::new();
    queue.push_line([0.0; 3], [1.0, 0.0, 0.0], [1.0; 4]);
    queue.push_overlay_line([0.0; 3], [0.0, 1.0, 0.0], [1.0; 4]);
    world.insert_resource(queue);

    let mut graph = RenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
        builder.write_depth("depth", acacia_gpu::TextureFormat::Depth32Float);
    });
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    let pass_count = graph.pass_count();

    ImmediateDepthFeature.build(&mut graph, &world);
    assert_eq!(graph.pass_count(), pass_count);
    ImmediateOverlayFeature.build(&mut graph, &world);
    assert_eq!(graph.pass_count(), pass_count + 1);
}

#[test]
fn render_core_clears_immediate_primitives_after_frame() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    {
        let queue = app.world.resource_mut::<ImmediateDrawQueue>();
        queue.push_line([0.0; 3], [1.0, 0.0, 0.0], [1.0; 4]);
        queue.push_overlay_triangle([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0; 4]);
    }

    app.update();

    assert!(app.world.resource::<ImmediateDrawQueue>().is_empty());
}
