use super::*;
use crate::error::RenderGraphError;
use crate::resource::ResourceSizing;
use acacia_rhi::TextureFormat;

const FORMAT: TextureFormat = TextureFormat::Rgba16Float;

fn scene() -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("lighting", |b| {
        b.write_color("hdr", FORMAT);
    });
    graph
}

fn blur(graph: &mut RhiRenderGraph) {
    graph.add_pass("blur", |b| {
        let input = b.read_scene_color();
        b.write_color_sized(
            "blurred_hdr",
            FORMAT,
            ResourceSizing::Matching {
                resource: input,
                scale: 1.0,
            },
        );
        b.publish_scene_color("blurred_hdr");
    });
}

#[test]
fn the_scene_color_is_hdr_until_a_pass_publishes_one() {
    let mut graph = scene();
    assert_eq!(graph.scene_color(), "hdr");

    blur(&mut graph);

    assert_eq!(graph.scene_color(), "blurred_hdr");
}

#[test]
fn a_pass_reads_the_scene_color_the_pass_before_it_published() {
    let mut graph = scene();
    blur(&mut graph);

    let mut read = None;
    let grade = graph.add_pass("grade", |b| {
        let input = b.read_scene_color();
        b.write_color_sized(
            "ldr",
            FORMAT,
            ResourceSizing::Matching {
                resource: input,
                scale: 1.0,
            },
        );
        read = Some(input);
    });

    let blurred = graph.resource_id("blurred_hdr").unwrap();
    assert_eq!(read, Some(blurred));
    assert!(graph.passes[grade.value()].reads.contains(&blurred));
}

#[test]
fn a_failed_pass_publishes_nothing() {
    let mut graph = scene();
    blur(&mut graph);

    let result = graph.try_add_pass("lens", |b| {
        b.write_color("lens_hdr", FORMAT);
        b.publish_scene_color("lens_hdr");
        Err(RenderGraphError::ResourceNotFound("lens_settings".into()))
    });

    assert!(result.is_err());
    assert_eq!(graph.scene_color(), "blurred_hdr");
}

#[test]
fn clearing_the_graph_forgets_the_published_scene_color() {
    let mut graph = scene();
    blur(&mut graph);

    graph.clear();

    assert_eq!(graph.scene_color(), "hdr");
}

#[test]
#[should_panic(expected = "a pass publishes only a colour texture it writes, not \"hdr\"")]
fn a_pass_publishes_only_a_texture_it_writes() {
    let mut graph = scene();
    graph.add_pass("grade", |b| {
        b.read("hdr");
        b.publish_scene_color("hdr");
    });
}
