use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_rhi::TextureFormat;
use glam::{Mat4, Quat};

use super::*;
use crate::debug::compiled_pass_names;
use crate::graph::RhiRenderGraph;

fn style() -> OutlineStyle {
    OutlineStyle {
        active: [1.0, 0.0, 0.0, 1.0],
        selected: [0.0, 1.0, 0.0, 0.6],
        hovered: [0.0, 0.0, 1.0, 0.6],
        hidden_opacity: 0.35,
        selection_width: 2.0,
        hover_width: 1.0,
    }
}

fn triangle(z: f32) -> [[f32; 3]; 3] {
    [[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]]
}

fn world(space: RenderViewSpace, shapes: Vec<OutlineShape>) -> World {
    let mut world = World::new();
    world.insert_resource(CurrentRenderView::new(
        None,
        space,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));
    world.insert_resource(RenderTargetSettings::default());
    world.insert_resource(SelectionOutline { style: style(), shapes });
    world
}

fn scene_graph() -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
        builder.write_depth(DEPTH, TextureFormat::Depth32Float);
    });
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |builder| {
        builder.read("ldr");
        builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
    });
    graph
}

#[test]
fn mask_vertices_carry_each_shape_kind() {
    let outline = SelectionOutline {
        style: style(),
        shapes: vec![
            OutlineShape {
                kind: OutlineKind::Hovered,
                triangles: vec![triangle(1.0)],
            },
            OutlineShape {
                kind: OutlineKind::Active,
                triangles: vec![triangle(2.0)],
            },
            OutlineShape {
                kind: OutlineKind::Selected,
                triangles: vec![triangle(3.0)],
            },
        ],
    };
    let vertices = outline.mask_vertices();
    assert_eq!(vertices.len(), 9);
    assert_eq!(vertices[0], [0.0, 0.0, 1.0, 2.0]);
    assert_eq!(vertices[4], [1.0, 0.0, 2.0, 0.0]);
    assert_eq!(vertices[8], [0.0, 1.0, 3.0, 1.0]);
}

#[test]
fn outline_draws_after_the_frame_it_rings() {
    let world = world(
        RenderViewSpace::World3D,
        vec![OutlineShape {
            kind: OutlineKind::Active,
            triangles: vec![triangle(0.0)],
        }],
    );
    let mut graph = scene_graph();
    crate::engine::run_feature_passes(&AcaciaSelectionOutlineFeature, &mut graph, &world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let compiled = graph.compile().expect("the outline graph should compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        vec!["scene", "composite", "selection_outline_mask", "selection_outline"]
    );
}

#[test]
fn nothing_to_outline_adds_no_pass() {
    let world = world(RenderViewSpace::World3D, Vec::new());
    let mut graph = scene_graph();
    crate::engine::run_feature_passes(&AcaciaSelectionOutlineFeature, &mut graph, &world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let compiled = graph.compile().expect("the graph should compile");
    assert_eq!(compiled_pass_names(&graph, &compiled), vec!["scene", "composite"]);
}

#[test]
fn outline_uniform_decodes_srgb_style_colors_only_for_srgb_targets() {
    let style = OutlineStyle {
        active: [110.0 / 255.0, 148.0 / 255.0, 204.0 / 255.0, 1.0],
        selected: [110.0 / 255.0, 148.0 / 255.0, 204.0 / 255.0, 0.6],
        hovered: [168.0 / 255.0, 165.0 / 255.0, 178.0 / 255.0, 0.6],
        hidden_opacity: 0.35,
        selection_width: 2.0,
        hover_width: 1.0,
    };
    let rect = (0, 0, 64, 64);

    let srgb_target = outline_uniform(style, rect, TextureFormat::Rgba8UnormSrgb);
    for (actual, srgb) in [
        (srgb_target.active, style.active),
        (srgb_target.selected, style.selected),
        (srgb_target.hovered, style.hovered),
    ] {
        let expected = acacia_core::Color::new(srgb[0], srgb[1], srgb[2], srgb[3])
            .to_linear()
            .to_array();
        assert_eq!(actual, expected);
    }

    let linear_target = outline_uniform(style, rect, TextureFormat::Rgba8Unorm);
    assert_eq!(linear_target.active, style.active);
    assert_eq!(linear_target.selected, style.selected);
    assert_eq!(linear_target.hovered, style.hovered);
}
